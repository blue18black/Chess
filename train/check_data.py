"""作った学習データを、作成とは別の方法で検査する。使い方: python train/check_data.py train/data/sets/1m"""
import hashlib
import json
import sys
from pathlib import Path

import numpy as np

from chessdata import RECORD, unpack

VALUE = np.array([1, 3, 3, 5, 9, 0, -1, -3, -3, -5, -9, 0])


def codes(d):
    n = np.empty((len(d), 32), np.uint8)
    n[:, ::2], n[:, 1::2] = d["pieces"] & 15, d["pieces"] >> 4
    return n, np.arange(32) < d["count"][:, None]


def main():
    folder = Path(sys.argv[1])
    meta = json.loads((folder / "meta.json").read_text(encoding="utf-8"))
    keys, ok = {}, True

    def check(name, good, note=""):
        nonlocal ok
        ok &= bool(good)
        print(f"{'OK' if good else 'NG'} {name} {note}")

    for part, info in meta["files"].items():
        path = folder / f"{part}.bin"
        d = np.fromfile(path, RECORD)
        check(f"{part}: 件数とハッシュが記録どおり", len(d) == info["positions"] and hashlib.sha256(path.read_bytes()).hexdigest() == info["sha256"], f"{len(d):,}局面")
        c, used = codes(d)
        check(f"{part}: 駒の数がマスの数と一致", (np.bitwise_count(d["occ"]) == d["count"]).all() and (c[~used] == 0).all())
        check(f"{part}: キングが1つずつ", (((c == 5) & used).sum(1) == 1).all() and (((c == 11) & used).sum(1) == 1).all())
        check(f"{part}: 相手のキングが取れる局面がない", not any(unpack(r).was_into_check() for r in d[:3000]))
        material = (VALUE[c] * used).sum(1)
        s = d["score"].astype(int)
        # 駒を捨てて攻める局面もあるので、個々の符号ではなく「駒得が大きいほど点数も上がる」ことを見る
        gain = np.abs(material)
        medians = [np.median((np.sign(material) * s)[(gain >= lo) & (gain <= hi)]) for lo, hi in ((1, 1), (2, 2), (3, 4), (5, 8), (9, 99))]
        check(f"{part}: 駒得が大きいほど点数も上がる", medians[0] > 0 and all(x < y for x, y in zip(medians, medians[1:])), "中央値 " + " → ".join(f"{m:+.0f}" for m in medians))
        body = np.column_stack([d["occ"], np.ascontiguousarray(d["pieces"]).view("<u8").reshape(-1, 2)])
        keys[part] = np.ascontiguousarray(body).view(np.dtype((np.void, 24))).ravel()
        check(f"{part}: 中に重複がない", len(np.unique(keys[part])) == len(d))
        q = np.percentile(np.abs(s), [25, 50, 75, 95]).astype(int)
        print(f"   点数の大きさ 25% {q[0]} / 中央 {q[1]} / 75% {q[2]} / 95% {q[3]}、同点 {(s == 0).mean():.1%}、平均 {np.clip(s, -1000, 1000).mean():+.0f}")
        print(f"   駒の数 平均{d['count'].mean():.1f}（" + "、".join(f"{lo}〜{hi}個 {((d['count'] >= lo) & (d['count'] <= hi)).mean():.0%}" for lo, hi in ((2, 7), (8, 15), (16, 23), (24, 32))) + f"）、読みの深さ 中央値{np.median(d['depth']):.0f}")
    common = np.intersect1d(keys["train"], keys["val"])
    check("学習用と検証用に同じ局面がない（駒の配置そのもので比較）", len(common) == 0, f"共通 {len(common)}件")
    against_engine(d, check)
    sys.exit(not ok)


def against_engine(d, check, count=400):
    """自作エンジン（手作りの評価 + 探索）に読ませ、データの点数と同じ向きになるかを見る。

    点差が小さい局面では、読みの浅さのために食い違うことがある（多く読ませるほど一致は増える）。
    データの向きの間違いを見つけるのが目的なので、大差の局面で比べる。
    """
    import chess.engine

    exe = next((p for p in Path(__file__).parent.parent.glob("engine/target/release/chess-engine*") if p.suffix in (".exe", "")), None)
    if not exe:
        print("-- エンジンが未ビルドなので、読み比べは省略")
        return
    picked = d[np.abs(d["score"].astype(int)) >= 800][:count]
    same = 0
    with chess.engine.SimpleEngine.popen_uci(str(exe.resolve())) as engine:
        for r in picked:
            score = engine.analyse(unpack(r), chess.engine.Limit(nodes=30_000), game=object())["score"].pov(True)
            same += (score.score(mate_score=32_000) > 0) == (r["score"] > 0)
    check("自作エンジンの読みと有利な側が一致", same / len(picked) > 0.95, f"8点以上の差がある{len(picked)}局面で {same / len(picked):.1%}")


if __name__ == "__main__":
    main()
