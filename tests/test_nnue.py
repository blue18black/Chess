"""NNUE の計算が Python と Rust で一致するかの検証（重みは乱数なので学習なしで動く）。

実行: train/.venv/Scripts/python -m pytest tests/test_nnue.py（先に engine で cargo build --release）
"""
import subprocess
import sys
from pathlib import Path

import chess
import numpy as np
import torch

ROOT = Path(__file__).parent.parent
sys.path[:0] = [str(ROOT / "train"), str(ROOT / "tests")]
from model import QA, Net, evaluate_quantized, features, quantize, save_quantized  # noqa: E402
from test_data import random_boards, records  # noqa: E402

EXE = next(p for p in (ROOT / "engine/target/release").glob("chess-engine*") if p.suffix in (".exe", ""))


def tensors(d):
    return torch.from_numpy(d["occ"].astype(np.int64)), torch.from_numpy(d["pieces"].copy())


def random_net():
    torch.manual_seed(5)
    net = Net()
    with torch.no_grad():
        net.bias.uniform_(-0.2, 0.8)
        net.out.weight.uniform_(-0.49, 0.49)
        net.out.bias.fill_(0.13)
    return net


def test_features_match_board():
    boards = random_boards(60)
    own, other, offsets = features(*tensors(records(boards)))
    ends = offsets.tolist()[1:] + [len(own)]
    for b, i, j in zip(boards, offsets.tolist(), ends):
        for side, got in ((b.turn, own), (not b.turn, other)):
            want = {(p.piece_type - 1 + 6 * (p.color != side)) * 64 + (sq if side else sq ^ 56) for sq, p in b.piece_map().items()}
            assert want == set(got[i:j].tolist())


def test_mirror_flips_files():
    boards = random_boards(20)
    occ, pieces = tensors(records(boards))
    a = features(occ, pieces, torch.ones(len(boards), dtype=torch.bool))
    b = features(*tensors(records([x.transform(chess.flip_horizontal) for x in boards])))
    for x, y in zip(a[:2], b[:2]):
        for i, j in zip(a[2].tolist(), a[2].tolist()[1:] + [len(x)]):
            assert sorted(x[i:j].tolist()) == sorted(y[i:j].tolist())


def test_rust_matches_python(tmp_path):
    boards = random_boards(3000, seed=9)
    net, x = random_net(), features(*tensors(records(boards)))
    q = quantize(net)
    save_quantized(q, tmp_path / "t.nnue")
    out = subprocess.run([EXE, "evals", tmp_path / "t.nnue"], input="\n".join(b.fen() for b in boards), capture_output=True, text=True, check=True)
    rust = np.array(out.stdout.split(), int)
    assert {b.turn for b in boards} == {True, False}
    assert np.array_equal(rust, evaluate_quantized(q, *x).numpy())
    assert rust.std() > 50


def test_bad_file_is_rejected(tmp_path):
    save_quantized(quantize(random_net()), tmp_path / "t.nnue")
    good = (tmp_path / "t.nnue").read_bytes()
    for bad in (good[:-1], b"X" + good[1:], good[:12] + bytes([QA - 1]) + good[13:]):
        (tmp_path / "bad.nnue").write_bytes(bad)
        r = subprocess.run([EXE, "evals", tmp_path / "bad.nnue"], input="", capture_output=True)
        assert r.returncode == 1
