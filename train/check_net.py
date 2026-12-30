"""学習した重みの検査。使い方: python train/check_net.py train/runs/<name> [データのフォルダ]

検証用の局面（学習に使っていない）で、PyTorch・整数版・Rust の答えと、手作りの評価との差を見る。
"""
import subprocess
import sys
from pathlib import Path

import numpy as np
import torch

from chessdata import RECORD, unpack
from model import SCALE, Net, evaluate_quantized, features, quantize
from train import load

ROOT = Path(__file__).parent.parent


def rust(fens, *net):
    exe = next(p for p in (ROOT / "engine/target/release").glob("chess-engine*") if p.suffix in (".exe", ""))
    return np.array(subprocess.run([exe, "evals", *net], input=fens, capture_output=True, text=True, check=True).stdout.split(), int)


def main():
    run = Path(sys.argv[1])
    data = Path(sys.argv[2] if len(sys.argv) > 2 else ROOT / "train/data/sets/860k")
    occ, pieces, score = load(data / "val.bin", "cpu")
    net = Net()
    net.load_state_dict(torch.load(run / "net.pt", map_location="cpu", weights_only=True))
    x = features(occ, pieces)
    with torch.no_grad():
        exact = net(*x).double().numpy() * SCALE
    q = quantize(net)
    ints = evaluate_quantized(q, *x).numpy()
    fens = "\n".join(unpack(r).fen() for r in np.fromfile(data / "val.bin", RECORD))
    engine, hand = rust(fens, run / "net.nnue"), rust(fens)
    score = score.numpy()

    same = np.array_equal(engine, ints)
    print(f"{'OK' if same else 'NG'} Rust と Python の整数計算が {len(ints):,}局面すべてで一致")
    gap = np.abs(engine - exact)
    win = np.abs(1 / (1 + np.exp(-engine / SCALE)) - 1 / (1 + np.exp(-exact / SCALE)))
    print(f"   整数にしたずれ（点数）: 平均 {gap.mean():.2f}、99% {np.quantile(gap, .99):.1f}、最大 {gap.max():.1f} / 勝率で最大 {win.max():.2%}")
    small = win.max() < 0.02
    print(f"{'OK' if small else 'NG'} 整数にしたずれが勝率で2%未満")

    def loss(v, s=SCALE):
        return np.mean((1 / (1 + np.exp(-v / s)) - 1 / (1 + np.exp(-score / SCALE))) ** 2)

    # 手作りの評価は点数の目盛りが違うので、いちばん有利になる目盛りに合わせて比べる
    s = min(range(100, 2001, 20), key=lambda s: loss(hand, s))
    print(f"   勝率の誤差（2乗平均）: NNUE {loss(engine):.5f} / 手作り {loss(hand, s):.5f}（目盛り {s}） / いつも互角と答える {loss(0 * hand):.5f}")
    big = np.abs(score) >= 100
    print(f"   1点以上の差がある局面で有利な側が合う: NNUE {np.mean((engine > 0) == (score > 0), where=big):.1%} / 手作り {np.mean((hand > 0) == (score > 0), where=big):.1%}")
    sys.exit(not (same and small))


if __name__ == "__main__":
    main()
