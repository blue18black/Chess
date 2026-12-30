"""UCIエンジン同士を自動で対局させ、勝敗とElo差（95%誤差つき）を出す。

同じ開始局面を先後入れ替えて2局ずつ指す。反則・時間切れ・異常終了は負けとし、別に数える。

例:
  python tests/match.py --a ENGINE --b ENGINE --limit-a tc=1+0.01 --limit-b nodes=5000 --pairs 40
  python tests/match.py --a ENGINE --b random --limit-a movetime=20 --pairs 20
ENGINE@3 のように書くと、対戦ページの強さ3で指す。
制限: tc=秒+加算秒 / nodes=N / movetime=ミリ秒 / depth=N
"""
import argparse
import math
import random
import time
from collections import Counter
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import chess
import chess.engine
import chess.pgn

FAULTS = ("反則", "時間切れ", "異常終了")


class RandomPlayer:
    def __init__(self, seed):
        self.rng = random.Random(seed)

    def play(self, board, limit, game=None):
        return chess.engine.PlayResult(self.rng.choice(list(board.legal_moves)), None)

    def quit(self):
        pass


def open_player(spec, seed, hash_mb, net=None):
    # 「実行ファイル@3」で、対戦ページの強さ3として動かす
    spec, _, level = spec.partition("@")
    if spec == "random":
        return RandomPlayer(seed)
    engine = chess.engine.SimpleEngine.popen_uci(str(Path(spec).resolve()))
    engine.configure({"Hash": hash_mb})
    if net:
        engine.configure({"EvalFile": net})
    if level:
        engine.configure({"Level": int(level), "Seed": seed})
    return engine


def parse_limit(s):
    kind, value = s.split("=")
    if kind == "tc":
        base, inc = value.split("+")
        return kind, float(base), float(inc)
    return kind, int(value), 0.0


def opening(rng, plies):
    while True:
        board = chess.Board()
        for _ in range(plies):
            moves = list(board.legal_moves)
            if not moves:
                break
            board.push(rng.choice(moves))
        if any(board.legal_moves) and not board.is_check():
            return [m for m in board.move_stack]


def ending(board):
    if board.is_checkmate():
        return "チェックメイト"
    if board.is_stalemate():
        return "ステイルメイト"
    if board.is_insufficient_material():
        return "駒不足"
    if board.is_fifty_moves():
        return "50手ルール"
    if board.is_repetition(3):
        return "千日手"
    return None


def play_game(players, limits, moves, margin):
    """players[0] が白。(白の得点, 終わり方, 最大の超過秒, 盤) を返す。"""
    board = chess.Board()
    for m in moves:
        board.push(m)
    clock = [limits[0][1], limits[1][1]]
    worst = 0.0
    game_id = object()
    while (how := ending(board)) is None:
        side = 0 if board.turn == chess.WHITE else 1
        kind, value, _ = limits[side]
        if kind == "tc":
            shown = [max(0.001, c) if limits[i][0] == "tc" else 60.0 for i, c in enumerate(clock)]
            limit = chess.engine.Limit(
                white_clock=shown[0], black_clock=shown[1], white_inc=limits[0][2], black_inc=limits[1][2]
            )
        elif kind == "movetime":
            limit = chess.engine.Limit(time=value / 1000)
        else:
            limit = chess.engine.Limit(**{kind: value})
        began = time.perf_counter()
        try:
            move = players[side].play(board, limit, game=game_id).move
        except chess.engine.EngineTerminatedError:
            return side, "異常終了", worst, board
        except chess.engine.EngineError:
            return side, "反則", worst, board
        used = time.perf_counter() - began
        if move is None or not board.is_legal(move):
            return side, "反則", worst, board
        if kind in ("tc", "movetime"):
            left = clock[side] - used if kind == "tc" else value / 1000 - used
            worst = max(worst, -left)
            if left < -margin:
                return side, "時間切れ", worst, board
            if kind == "tc":
                clock[side] = max(0.0, left) + limits[side][2]
        board.push(move)
    score = 0.5 if how != "チェックメイト" else (0.0 if board.turn == chess.WHITE else 1.0)
    return score, how, worst, board


def run_pairs(job):
    a, seeds = job
    specs, limits = (a.a, a.b), (parse_limit(a.limit_a), parse_limit(a.limit_b))
    nets = (a.net_a, a.net_b)
    players = [open_player(s, seeds[0] * 2 + i, a.hash, nets[i]) for i, s in enumerate(specs)]
    out = []
    try:
        for seed in seeds:
            moves = opening(random.Random(seed), a.opening_plies)
            pair, records = 0.0, []
            for a_is_white in (True, False):
                order = (0, 1) if a_is_white else (1, 0)
                score, how, worst, board = play_game([players[i] for i in order], [limits[i] for i in order], moves, a.margin / 1000)
                if how in FAULTS:
                    # score には反則側の番号（0=白）が入っている
                    how = f"{how}({'AB'[order[score]]})"
                    score = float(score)
                pair += score if a_is_white else 1 - score
                g = chess.pgn.Game.from_board(board)
                g.headers.update(White="AB"[order[0]], Black="AB"[order[1]], Event=f"seed {seed}", Termination=how)
                g.headers["Result"] = {1.0: "1-0", 0.0: "0-1", 0.5: "1/2-1/2"}[score]
                records.append((score if a_is_white else 1 - score, how, worst, board.ply(), str(g)))
                if how.startswith("異常終了"):
                    for p in players:
                        try:
                            p.quit()
                        except chess.engine.EngineError:
                            pass
                    players = [open_player(s, seed * 2 + i, a.hash, nets[i]) for i, s in enumerate(specs)]
            out.append((pair, records))
    finally:
        for p in players:
            p.quit()
    return out


def elo(rate):
    rate = min(max(rate, 1e-6), 1 - 1e-6)
    return round(-400 * math.log10(1 / rate - 1), 1) + 0.0  # -0 を 0 にする


def summary(pairs):
    """2局1組の得点のばらつきから誤差を求める（同じ開始局面の2局は独立でないため）。"""
    n = len(pairs)
    rates = [p / 2 for p in pairs]
    mean = sum(rates) / n
    if mean in (0.0, 1.0):
        return f"得点率 {mean:.1%}（全勝/全敗のためElo差は計算できない）"
    var = sum((r - mean) ** 2 for r in rates) / max(1, n - 1)
    half = 1.96 * math.sqrt(var / n)
    lo, hi = mean - half, mean + half
    text = lambda r: "計算不能" if r <= 0 or r >= 1 else f"{elo(r):+.0f}"
    return f"得点率 {mean:.1%}  Elo差 {elo(mean):+.0f}（95%区間 {text(lo)} 〜 {text(hi)}）"


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--a", required=True)
    ap.add_argument("--b", required=True)
    ap.add_argument("--net-a", help="Aの重みファイル（none なら手作りの評価）")
    ap.add_argument("--net-b")
    ap.add_argument("--limit-a", default="tc=1+0.01")
    ap.add_argument("--limit-b", default="tc=1+0.01")
    ap.add_argument("--pairs", type=int, default=20)
    ap.add_argument("--workers", type=int, default=6)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--opening-plies", type=int, default=8)
    ap.add_argument("--hash", type=int, default=16)
    ap.add_argument("--margin", type=float, default=20, help="時間切れとみなすまでの猶予（ミリ秒）")
    ap.add_argument("--pgn", type=Path)
    a = ap.parse_args()
    began = time.time()
    # 1組ずつ配り、終わるのが遅い対局に引きずられないようにする
    jobs = [(a, [a.seed + i]) for i in range(a.pairs)]
    results = []
    with ProcessPoolExecutor(a.workers) as ex:
        for part in ex.map(run_pairs, jobs):
            results += part
    games = [g for _, records in results for g in records]
    wdl = Counter(g[0] for g in games)
    print(f"A={Path(a.a).name} [{a.limit_a}]  B={Path(a.b).name} [{a.limit_b}]  seed={a.seed}")
    print(f"{len(games)}局 ({time.time() - began:.0f}秒)  A: {wdl[1.0]}勝 {wdl[0.0]}敗 {wdl[0.5]}分  平均{sum(g[3] for g in games) / len(games):.0f}手(半手)")
    print(summary([p for p, _ in results]))
    print("終わり方: " + " / ".join(f"{k} {v}" for k, v in Counter(g[1] for g in games).most_common()))
    print(f"持ち時間の最大超過: {max(g[2] for g in games) * 1000:.1f}ミリ秒")
    if a.pgn:
        a.pgn.write_text("\n\n".join(g[4] for g in games) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
