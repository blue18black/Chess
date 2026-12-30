"""学習データの1局面の形式と、その変換。

局面はいつも「手番側が白」になるように上下と色を入れ替えて持つ。白黒を入れ替えただけの局面は
同じ記録になるので、重複としてまとめられる。点数も手番側から見た値。
"""
import chess
import numpy as np

RECORD = np.dtype([
    ("occ", "<u8"),          # 駒のあるマス（a1=ビット0）
    ("pieces", "u1", (16,)),  # 駒のあるマスの順に4ビットずつ。0〜5=手番側の歩馬象車女王、6〜11=相手側
    ("score", "<i2"),        # 手番側から見た点数（センチポーン）
    ("depth", "u1"),
    ("count", "u1"),         # 駒の数
])
SCORE_LIMIT = 32_000


def pack(board: chess.Board, white_cp: int, depth: int):
    """white_cp は白から見た点数（Lichess の形式）。"""
    black = board.turn == chess.BLACK
    flip = 56 if black else 0
    squares = sorted((sq ^ flip, p.piece_type - 1 + (6 if p.color != board.turn else 0)) for sq, p in board.piece_map().items())
    occ, nibbles = 0, [0] * 32
    for i, (sq, code) in enumerate(squares):
        occ |= 1 << sq
        nibbles[i] = code
    score = max(-SCORE_LIMIT, min(SCORE_LIMIT, -white_cp if black else white_cp))
    return occ, [nibbles[i] | nibbles[i + 1] << 4 for i in range(0, 32, 2)], score, min(depth, 255), len(squares)


def unpack(rec) -> chess.Board:
    """記録から盤を作る（手番側が白）。キャスリング権などは持っていない。"""
    board = chess.Board(None)
    occ, i = int(rec["occ"]), 0
    while occ:
        sq = (occ & -occ).bit_length() - 1
        occ &= occ - 1
        code = int(rec["pieces"][i // 2]) >> (4 * (i % 2)) & 15
        board.set_piece_at(sq, chess.Piece(code % 6 + 1, code < 6))
        i += 1
    return board


def position_hash(records) -> np.ndarray:
    """駒の配置だけから決まる64ビットの値。点数や深さは含めない。"""
    words = np.column_stack([records["occ"], np.ascontiguousarray(records["pieces"]).view("<u8").reshape(-1, 2)])
    h = np.full(len(records), 0x9E3779B97F4A7C15, np.uint64)
    with np.errstate(over="ignore"):
        for w in words.T:
            h ^= w
            h ^= h >> np.uint64(30)
            h *= np.uint64(0xBF58476D1CE4E5B9)
            h ^= h >> np.uint64(27)
            h *= np.uint64(0x94D049BB133111EB)
            h ^= h >> np.uint64(31)
    return h


def is_validation(hashes, percent):
    """局面の内容だけで決まる振り分け。データを増やしても、同じ局面はいつも同じ側に入る。"""
    return (hashes >> np.uint64(20)) % np.uint64(100) < np.uint64(percent)
