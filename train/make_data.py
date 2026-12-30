"""Lichess の評価済み局面から、学習用と検証用のデータを作る。

除くもの: 詰みが見えている局面 / チェック中 / 最善手が駒取り・昇格 / 表記がおかしい局面
駒の取り合いだけを読んだ点数（自作エンジンの手作り評価）と --max-gap 点より離れた局面も除く。
隠れた戦術で決まっている局面で、探索が読むべきものを評価に覚えさせると弱くなる（対局で確認済み）。
先に engine で cargo build --release が必要。
同じ局面（白黒を入れ替えただけのものも含む）は、最も深く読まれた1つにまとめる。

使い方: train/.venv/Scripts/python train/make_data.py --positions 1000000
"""
import argparse
import hashlib
import json
import subprocess
import time
from collections import Counter
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import chess
import numpy as np

from chessdata import RECORD, is_validation, pack, position_hash, unpack
from inspect_data import lines

HERE = Path(__file__).parent
CHUNK = 20_000


def engine_path():
    found = [p for p in (HERE.parent / "engine/target/release").glob("chess-engine*") if p.suffix in (".exe", "")]
    if not found:
        raise SystemExit("先に engine で cargo build --release を実行してください")
    return str(found[0].resolve())


def convert(chunk, engine, max_gap):
    rows, why = [], Counter()
    for line in chunk:
        d = json.loads(line)
        best = max(d["evals"], key=lambda e: (e["depth"], e["knodes"]))
        pv = best["pvs"][0]
        if "cp" not in pv:
            why["詰みが見えている"] += 1
            continue
        board = chess.Board(d["fen"])
        if not board.is_valid():
            why["表記がおかしい"] += 1
            continue
        if board.is_check():
            why["チェック中"] += 1
            continue
        if not pv.get("line"):
            why["最善手がない"] += 1
            continue
        move = chess.Move.from_uci(pv["line"].split()[0])
        if board.is_capture(move) or move.promotion:
            why["最善手が駒取り・昇格"] += 1
            continue
        rows.append(pack(board, pv["cp"], best["depth"]))
    data = np.array(rows, RECORD)
    fens = "\n".join(unpack(r).fen() for r in data)
    out = subprocess.run([engine, "quiet"], input=fens, capture_output=True, text=True, check=True).stdout
    settled = np.array(out.split(), int).reshape(-1, 2)[:, 1]
    keep = np.abs(data["score"].astype(int) - settled) <= max_gap
    why["駒の損得と点数が大きく違う"] += int((~keep).sum())
    return data[keep], why, len(chunk)


def chunks(path):
    out = []
    for line in lines(path):
        out.append(line)
        if len(out) == CHUNK:
            yield out
            out = []
    if out:
        yield out


def convert_all(path, workers, *options):
    """メモリを使いすぎないよう、先に読み込む量を抑えながら並列に変換する。"""
    with ProcessPoolExecutor(workers) as ex:
        waiting = []
        for c in chunks(path):
            waiting.append(ex.submit(convert, c, *options))
            if len(waiting) >= workers * 3:
                yield waiting.pop(0).result()
        for f in waiting:
            yield f.result()


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--source", type=Path, default=HERE / "data/raw/lichess_eval.head.zst")
    ap.add_argument("--out", type=Path, default=HERE / "data/sets")
    ap.add_argument("--positions", type=int, required=True, help="学習用と検証用を合わせた局面数")
    ap.add_argument("--max-gap", type=int, default=300)
    ap.add_argument("--val-percent", type=int, default=5)
    ap.add_argument("--seed", type=int, default=20261230)
    ap.add_argument("--workers", type=int, default=8)
    a = ap.parse_args()
    began = time.time()

    parts, why, read, kept = [], Counter(), 0, 0
    for rows, w, n in convert_all(a.source, a.workers, engine_path(), a.max_gap):
        parts.append(rows)
        why += w
        read += n
        kept += len(rows)
        if kept >= a.positions * 1.02:  # 重複をまとめる分の余裕
            break
    data = np.concatenate(parts)
    hashes = position_hash(data)
    # 同じ局面が並ぶようにし、その中で最も深い読みを先頭にする
    order = np.lexsort((np.arange(len(data)), -data["depth"].astype(np.int16), hashes))
    data, hashes = data[order], hashes[order]
    first = np.r_[True, hashes[1:] != hashes[:-1]]
    why["同じ局面をまとめた"] = int((~first).sum())
    data, hashes = data[first], hashes[first]

    rng = np.random.default_rng(a.seed)
    shuffle = rng.permutation(len(data))[: a.positions]
    if len(shuffle) < a.positions:
        raise SystemExit(f"局面が足りません: {len(shuffle):,} / {a.positions:,}（元データをもっと取得してください）")
    data, hashes = data[shuffle], hashes[shuffle]
    val = is_validation(hashes, a.val_percent)
    if np.intersect1d(hashes[val], hashes[~val]).size:
        raise SystemExit("学習用と検証用に同じ局面が入っています")

    name = f"{a.positions // 1_000_000}m" if a.positions % 1_000_000 == 0 else f"{a.positions // 1000}k"
    out = a.out / name
    out.mkdir(parents=True, exist_ok=True)
    source_info = a.source.with_suffix(".json")
    meta = {
        "source": json.loads(source_info.read_text(encoding="utf-8")) if source_info.exists() else str(a.source),
        "license": "CC0",
        "settings": {"positions": a.positions, "max_gap": a.max_gap, "val_percent": a.val_percent, "seed": a.seed},
        "read": read,
        "removed": dict(why),
        "files": {},
    }
    for part, rows in (("train", data[~val]), ("val", data[val])):
        path = out / f"{part}.bin"
        rows.tofile(path)
        meta["files"][part] = {"positions": len(rows), "bytes": path.stat().st_size, "sha256": hashlib.sha256(path.read_bytes()).hexdigest()}
    (out / "meta.json").write_text(json.dumps(meta, ensure_ascii=False, indent=2), encoding="utf-8")

    print(f"{read:,}局面を読んだ（{time.time() - began:.0f}秒）")
    for k, v in why.most_common():
        print(f"  除いた: {k} {v:,}（{v / read:.1%}）")
    for part, f in meta["files"].items():
        print(f"{part}: {f['positions']:,}局面 {f['bytes'] / 1e6:.1f}MB")


if __name__ == "__main__":
    main()
