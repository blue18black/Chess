"""自作の合法手生成を python-chess と照合する。

ランダムに指し進めた全局面で、FEN・合法手・棋譜表記（10手ごと）・チェック・駒不足・50手・千日手を比べる。
使い方: train/.venv/Scripts/python tests/crosscheck_movegen.py [--games 1200] [--workers 6]
"""
import argparse
import random
import subprocess
import time
from collections import Counter
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import chess

ENGINE = Path(__file__).parent.parent / "engine/target/release/chess-engine.exe"
if not ENGINE.exists():
    ENGINE = ENGINE.with_suffix("")

STARTS = [
    chess.STARTING_FEN,
    "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
    "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
    "r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1",
    "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1",
    "4k3/pppppppp/8/8/8/8/PPPPPPPP/4K3 w - - 0 1",
    "2b1k3/8/8/8/8/8/8/4KBN1 w - - 0 1",
]


def run(job):
    seed, games = job
    rng = random.Random(seed)
    lines, expected, sans, seen = [], [], [], Counter()
    for g in range(games):
        board = chess.Board(STARTS[g % len(STARTS)])
        start = board.fen()
        for ply in range(rng.randint(40, 240)):
            legal = sorted(m.uci() for m in board.legal_moves)
            flags = (
                board.is_check(),
                board.is_insufficient_material(),
                board.is_fifty_moves(),
                board.is_repetition(3),
            )
            over = not legal or any(flags[1:])
            expected.append("|".join([board.fen(), " ".join(legal), *(str(int(f)) for f in (*flags, over))]))
            sans.append(" ".join(board.san(chess.Move.from_uci(u)) for u in legal) if ply % 10 == 0 else None)
            for name, hit in zip(("チェック", "駒不足", "50手", "千日手"), flags):
                seen[name] += hit
            seen["メイト"] += board.is_checkmate()
            seen["ステイルメイト"] += board.is_stalemate()
            if not legal:
                break
            move = rng.choice(list(board.legal_moves))
            # ときどき直前の自分の手を戻し、千日手を起きやすくする
            if len(board.move_stack) >= 2 and rng.random() < 0.3:
                last = board.move_stack[-2]
                back = chess.Move(last.to_square, last.from_square)
                if board.is_legal(back):
                    move = back
            seen["キャスリング"] += board.is_castling(move)
            seen["アンパッサン"] += board.is_en_passant(move)
            seen["昇格"] += move.promotion is not None
            board.push(move)
        else:
            # 最後の着手後の局面はエンジンも出力するので、照合対象に含めない
            board.pop()
        lines.append(f"{start};{' '.join(m.uci() for m in board.move_stack)}")
    res = subprocess.run([ENGINE, "replay"], input="\n".join(lines) + "\n", capture_output=True, text=True, encoding="utf-8")
    if res.returncode:
        raise SystemExit(f"seed={seed}: {res.stderr}")
    actual = res.stdout.splitlines()
    for a, e, san in zip(actual, expected, sans):
        a, _, a_san = a.rpartition("|")
        if san is not None and a_san != san:
            raise SystemExit(f"棋譜表記が不一致 seed={seed}\n{e}\n自作        : {a_san}\npython-chess: {san}")
        if a != e:
            raise SystemExit(f"不一致 seed={seed}\n自作        : {a}\npython-chess: {e}")
    if len(actual) != len(expected):
        raise SystemExit(f"局面数が不一致 seed={seed}: {len(actual)} / {len(expected)}")
    return len(expected), seen


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--games", type=int, default=1200)
    ap.add_argument("--workers", type=int, default=6)
    ap.add_argument("--seed", type=int, default=1)
    a = ap.parse_args()
    began = time.time()
    per = max(1, a.games // a.workers)
    total, seen = 0, Counter()
    with ProcessPoolExecutor(a.workers) as ex:
        for n, s in ex.map(run, [(a.seed + i, per) for i in range(a.workers)]):
            total += n
            seen += s
    print(f"一致: {per * a.workers}局 {total}局面 ({time.time() - began:.0f}秒)")
    print(" / ".join(f"{k} {v}" for k, v in seen.items()))
