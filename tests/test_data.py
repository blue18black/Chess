"""学習データの変換の検証。実行: train/.venv/Scripts/python -m pytest tests/test_data.py"""
import random
import sys
from pathlib import Path

import chess
import numpy as np

sys.path.insert(0, str(Path(__file__).parent.parent / "train"))
from chessdata import RECORD, is_validation, pack, position_hash, unpack  # noqa: E402


def random_boards(n, seed=1):
    rng, out = random.Random(seed), []
    while len(out) < n:
        b = chess.Board()
        for _ in range(rng.randint(1, 150)):
            moves = list(b.legal_moves)
            if not moves:
                break
            b.push(rng.choice(moves))
        out.append(b)
    return out


def records(boards, cps=None, depth=20):
    cps = cps or [0] * len(boards)
    return np.array([pack(b, cp, depth) for b, cp in zip(boards, cps)], RECORD)


def test_round_trip():
    boards = random_boards(300)
    assert {b.turn for b in boards} == {True, False}
    for b, r in zip(boards, records(boards)):
        expected = b if b.turn else b.mirror()
        assert unpack(r).board_fen() == expected.board_fen()
        assert r["count"] == len(b.piece_map())


def test_mirrored_positions_are_the_same():
    boards = random_boards(300)
    a, b = records(boards, [35] * 300), records([x.mirror() for x in boards], [-35] * 300)
    assert (a == b).all()
    assert (position_hash(a) == position_hash(b)).all()


def test_score_is_from_the_side_to_move():
    b = chess.Board("4k3/8/8/8/8/8/8/Q3K3 b - - 0 1")
    assert pack(b, 900, 20)[2] == -900
    b.turn = chess.WHITE
    assert pack(b, 900, 20)[2] == 900
    assert pack(b, 99_999, 20)[2] == 32_000


def test_hash_ignores_score_but_not_position():
    boards = list({b.board_fen() + str(b.turn): b for b in random_boards(3000)}.values())
    a, b = records(boards, depth=10), records(boards, [50] * len(boards), depth=30)
    assert (position_hash(a) == position_hash(b)).all()
    distinct = {r.tobytes() for r in a}
    assert len(np.unique(position_hash(a))) == len(distinct)


def test_split_depends_only_on_the_position():
    h = np.random.default_rng(1).integers(0, 2**63, 200_000, dtype=np.uint64)
    v = is_validation(h, 5)
    assert abs(v.mean() - 0.05) < 0.003
    assert (is_validation(h[::-1], 5) == v[::-1]).all()
