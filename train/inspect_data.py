"""Lichess の評価済み局面データ（途中まででもよい）の中身と偏りを調べる。

使い方: train/.venv/Scripts/python train/inspect_data.py train/data/raw/lichess_eval.head.zst
"""
import argparse
import json
import os
import random
import statistics
from collections import Counter

import chess
import zstandard


def lines(path):
    """圧縮を解きながら1行ずつ返す。末尾の途切れた行は捨てる。"""
    with open(path, "rb") as f:
        reader = zstandard.ZstdDecompressor().stream_reader(f, read_across_frames=True)
        rest = b""
        while True:
            try:
                chunk = reader.read(1 << 22)
            except zstandard.ZstdError:
                break
            if not chunk:
                break
            *full, rest = (rest + chunk).split(b"\n")
            yield from full


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("path")
    ap.add_argument("--sample", type=int, default=40_000, help="盤を作って詳しく調べる局面数")
    ap.add_argument("--seed", type=int, default=1)
    a = ap.parse_args()
    rng = random.Random(a.seed)

    raw = 0
    seen, boards = set(), set()
    depth, sample = [], []
    kinds, cps, pieces, stm, block = Counter(), Counter(), Counter(), Counter(), []
    n = 0
    for line in lines(a.path):
        raw += len(line) + 1
        d = json.loads(line)
        n += 1
        fen = d["fen"]
        seen.add(hash(fen))
        boards.add(hash(" ".join(fen.split()[:2])))
        best = max(d["evals"], key=lambda e: (e["depth"], e["knodes"]))
        pv = best["pvs"][0]
        depth.append(best["depth"])
        count = sum(c.isalpha() for c in fen.split()[0])
        pieces[min(count // 4 * 4, 32)] += 1
        stm[fen.split()[1]] += 1
        if "mate" in pv:
            kinds["詰みあり"] += 1
        else:
            kinds["点数"] += 1
            v = abs(pv["cp"])
            cps["0" if v == 0 else "1-50" if v <= 50 else "51-200" if v <= 200 else "201-500" if v <= 500 else "501-1000" if v <= 1000 else "1001-"] += 1
        if n % 50_000 == 0:
            block.append((n, round(statistics.mean(depth[-50_000:]), 1), fen))
        # 全体から均等に選ぶ（貯水池サンプリング）
        item = (fen, pv)
        if len(sample) < a.sample:
            sample.append(item)
        elif (j := rng.randrange(n)) < a.sample:
            sample[j] = item

    pct = lambda c, total: " / ".join(f"{k}: {v / total:.1%}" for k, v in c)


    size = os.path.getsize(a.path)
    print(f"圧縮 {size / 1e6:.1f}MB → 展開 {raw / 1e6:.0f}MB、{n:,}局面（1局面あたり圧縮 {size / n:.1f}バイト）")
    print(f"FENの重複 {n - len(seen):,}件、盤と手番だけで見た重複 {n - len(boards):,}件")
    q = statistics.quantiles(depth, n=20)
    print(f"読みの深さ 中央値{statistics.median(depth)}（下位5% {q[0]:.0f}、上位5% {q[-1]:.0f}）")
    print("種類:", pct(kinds.most_common(), n))
    order = ["0", "1-50", "51-200", "201-500", "501-1000", "1001-"]
    print("点数の大きさ(cp):", pct([(k, cps[k]) for k in order], n))
    print("駒の数:", pct([(f"{k}〜{min(k + 3, 32)}", pieces[k]) for k in sorted(pieces)], n))
    print("手番:", pct(stm.most_common(), n))
    print("並び順の確認（5万局面ごと）:")
    for m, dep, fen in block[:: max(1, len(block) // 5)]:
        print(f"  {m:>9,} 平均深さ{dep} {fen}")

    c = Counter()
    for fen, pv in sample:
        b = chess.Board(fen)
        bad = not b.is_valid()
        c["不正な局面"] += bad
        if bad:
            continue
        check = b.is_check()
        m = chess.Move.from_uci(pv["line"].split()[0]) if pv.get("line") else None
        if m and not b.is_legal(m):  # e1h1 形式のキャスリング
            m = b.parse_uci(m.uci()) if b.is_castling(m) else None
            c["最善手が読めない"] += m is None
        noisy = bool(m) and (b.is_capture(m) or m.promotion is not None)
        c["チェック中"] += check
        c["最善手が駒取り・昇格"] += noisy
        c["静かで点数つき（学習に使える）"] += not check and not noisy and "cp" in pv
    print(f"抜き出した{len(sample):,}局面:", pct(c.items(), len(sample)))


if __name__ == "__main__":
    main()
