"""NNUE の形と、整数にした重みの書き出し・計算。

入力 768（駒12種 × 64マス）→ 256 を手番側と相手側の2視点で → 1。
活性化は 0〜1 に切ってから2乗。出力 × SCALE が手番側から見た点数（センチポーン）になる。
"""
import struct

import numpy as np
import torch
from torch import nn

HIDDEN = 256
SCALE = 400        # 点数 400 がおよそ勝率 73% にあたる（勝率 = sigmoid(点数 / SCALE)）
QA, QB = 255, 256  # 1層目と2層目の重みを整数にするときの倍率
LIMIT, OUT_LIMIT = 1.98, 127 / QB  # 重みの上限。出力側は 255 × 127 が16ビットに収まるように決めた
MAGIC = b"CHNNUE01"


class Net(nn.Module):
    def __init__(self, hidden=HIDDEN):
        super().__init__()
        self.features = nn.EmbeddingBag(768, hidden, mode="sum")
        self.bias = nn.Parameter(torch.zeros(hidden))
        self.out = nn.Linear(hidden * 2, 1)
        nn.init.uniform_(self.features.weight, -0.1, 0.1)

    def forward(self, own, other, offsets):
        a = self.features(own, offsets) + self.bias
        b = self.features(other, offsets) + self.bias
        x = torch.cat([a, b], 1).clamp(0, 1)
        return self.out(x * x).squeeze(1)

    @torch.no_grad()
    def clip(self):
        self.out.weight.clamp_(-OUT_LIMIT, OUT_LIMIT)
        for p in (self.features.weight, self.bias):
            p.clamp_(-LIMIT, LIMIT)


def features(occ, pieces, mirror=None):
    """記録（occ: int64, pieces: uint8×16）を、2視点の入力番号と局面ごとの開始位置にする。"""
    bits = (occ.unsqueeze(1) >> torch.arange(64, device=occ.device)) & 1
    row, sq = bits.nonzero(as_tuple=True)
    count = bits.sum(1)
    offsets = count.cumsum(0) - count
    order = torch.arange(len(row), device=occ.device) - offsets[row]
    code = (pieces[row, order >> 1].long() >> (4 * (order & 1))) & 15
    if mirror is not None:
        sq = torch.where(mirror[row], sq ^ 7, sq)
    return code * 64 + sq, (code + 6) % 12 * 64 + (sq ^ 56), offsets


def quantize(net):
    def ints(t, q):
        return np.rint(t.detach().cpu().double().numpy() * q).astype(np.int64)

    q = {"features": ints(net.features.weight, QA), "bias": ints(net.bias, QA),
         "out": ints(net.out.weight[0], QB), "out_bias": int(ints(net.out.bias, QA * QB)[0])}
    # 途中の値が決してあふれないことを、最悪の場合で確かめる
    assert np.abs(q["features"]).max() * 32 + np.abs(q["bias"]).max() < 2**15
    assert np.abs(q["out"]).max() * QA < 2**15
    assert max(q["out"].clip(0).sum(), -q["out"].clip(None, 0).sum()) * QA * QA < 2**31
    return q


def save_quantized(q, path):
    with open(path, "wb") as f:
        f.write(MAGIC + struct.pack("<4i", len(q["bias"]), QA, QB, SCALE))
        for name in ("features", "bias", "out"):
            f.write(q[name].astype("<i2").tobytes())
        f.write(struct.pack("<i", q["out_bias"]))


def evaluate_quantized(q, own, other, offsets):
    """Rust 側と1点もずれないはずの、整数だけの計算。"""
    device = own.device
    w = torch.tensor(q["features"], device=device)
    row = torch.repeat_interleave(torch.arange(len(offsets), device=device), torch.diff(offsets, append=torch.tensor([len(own)], device=device)))
    acc = [torch.tensor(q["bias"], device=device).repeat(len(offsets), 1).index_add_(0, row, w[i]) for i in (own, other)]
    x = torch.cat(acc, 1).clamp(0, QA)
    total = (x * x * torch.tensor(q["out"], device=device)).sum(1)
    total = torch.div(total, QA, rounding_mode="trunc") + q["out_bias"]
    return torch.div(total * SCALE, QA * QB, rounding_mode="trunc")
