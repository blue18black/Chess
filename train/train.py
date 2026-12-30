"""NNUE を学習する。

使い方: python train/train.py --name first --data train/data/sets/1m
結果は train/runs/<name>/ に入る: 設定と経過（run.json）、重み（net.pt）、整数にした重み（net.nnue）。
"""
import argparse
import hashlib
import json
import time
from pathlib import Path

import numpy as np
import torch

from chessdata import RECORD
from model import SCALE, Net, features, quantize, save_quantized

HERE = Path(__file__).parent


def load(path, device):
    d = np.fromfile(path, RECORD)
    return (torch.from_numpy(d["occ"].astype(np.int64)).to(device), torch.from_numpy(d["pieces"].copy()).to(device),
            torch.from_numpy(d["score"].astype(np.float32)).to(device))


def loss_of(output, score):
    """勝率どうしの差の2乗。"""
    return (torch.sigmoid(output) - torch.sigmoid(score / SCALE)).square().mean()


@torch.no_grad()
def validate(net, data, batch=65536):
    occ, pieces, score = data
    total = sum(loss_of(net(*features(occ[i:i + batch], pieces[i:i + batch])), score[i:i + batch]).item() * len(occ[i:i + batch])
                for i in range(0, len(occ), batch))
    return total / len(occ)


def main():
    a = argparse.ArgumentParser()
    a.add_argument("--name", required=True)
    a.add_argument("--data", type=Path, default=HERE / "data/sets/860k")
    a.add_argument("--epochs", type=int, default=40)
    a.add_argument("--batch", type=int, default=4096)
    a.add_argument("--lr", type=float, default=1e-3)
    a.add_argument("--decay", type=float, default=0.3)
    a.add_argument("--mirror", type=int, default=1, help="1なら、半分の局面を左右反転して学ぶ")
    a.add_argument("--seed", type=int, default=20261230)
    a = a.parse_args()

    torch.manual_seed(a.seed)
    device = "cuda" if torch.cuda.is_available() else "cpu"
    train, val = load(a.data / "train.bin", device), load(a.data / "val.bin", device)
    net = Net().to(device)
    opt = torch.optim.AdamW(net.parameters(), lr=a.lr, weight_decay=a.decay)
    n = len(train[0])
    steps = -(-n // a.batch)
    plan = torch.optim.lr_scheduler.OneCycleLR(opt, a.lr, total_steps=steps * a.epochs, pct_start=0.05, final_div_factor=100)
    out = HERE / "runs" / a.name
    out.mkdir(parents=True, exist_ok=True)
    history, start = [], time.time()
    for epoch in range(1, a.epochs + 1):
        order, total = torch.randperm(n, device=device), torch.zeros((), device=device)
        for i in range(0, n, a.batch):
            pick = order[i:i + a.batch]
            mirror = torch.rand(len(pick), device=device) < 0.5 if a.mirror else None
            loss = loss_of(net(*features(train[0][pick], train[1][pick], mirror)), train[2][pick])
            opt.zero_grad(set_to_none=True)
            loss.backward()
            opt.step()
            net.clip()
            plan.step()
            total += loss.detach() * len(pick)
        history.append({"epoch": epoch, "train": total.item() / n, "val": validate(net, val)})
        if epoch % 5 == 0 or epoch == 1:
            print(f"{a.name} {epoch:3}周  学習 {history[-1]['train']:.6f}  検証 {history[-1]['val']:.6f}  {time.time() - start:.0f}秒", flush=True)

    torch.save(net.state_dict(), out / "net.pt")
    save_quantized(quantize(net), out / "net.nnue")
    settings = {k: v.as_posix() if isinstance(v, Path) else v for k, v in vars(a).items()}
    (out / "run.json").write_text(json.dumps({
        "settings": settings, "scale": SCALE, "torch": torch.__version__, "device": device,
        "data": json.loads((a.data / "meta.json").read_text(encoding="utf-8"))["files"],
        "net_sha256": hashlib.sha256((out / "net.nnue").read_bytes()).hexdigest(),
        "seconds": round(time.time() - start), "history": history}, ensure_ascii=False, indent=1), encoding="utf-8")


if __name__ == "__main__":
    main()
