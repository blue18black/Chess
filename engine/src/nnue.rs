//! 学習したニューラルネット（NNUE）の評価。重みは train/train.py が書き出した整数。
//! 768入力 → 256を手番側・相手側の2視点で → 1。活性化は 0〜QA に切ってから2乗。
use crate::bitboard::Bits;
use crate::position::Position;

pub const HIDDEN: usize = 256;
const QA: i32 = 255;
const QB: i32 = 256;
const SCALE: i32 = 400;
const MAGIC: &[u8; 8] = b"CHNNUE01";

type Row = [i16; HIDDEN];

pub struct Network {
    features: Box<[Row]>,
    bias: Row,
    out: [Row; 2],
    out_bias: i32,
}

/// 駒（白0〜5、黒6〜11）とマスから、白視点・黒視点の入力番号を出す。
fn inputs(piece: usize, sq: usize) -> [usize; 2] {
    [piece * 64 + sq, (piece + 6) % 12 * 64 + (sq ^ 56)]
}

impl Network {
    pub fn from_bytes(data: &[u8]) -> Result<Network, String> {
        let int = |at: usize| i32::from_le_bytes(data[at..at + 4].try_into().unwrap());
        let rows = 768 + 1 + 2;
        if data.len() != 24 + rows * HIDDEN * 2 + 4 || &data[..8] != MAGIC {
            return Err("重みファイルの形式が違います".into());
        }
        if [int(8), int(12), int(16), int(20)] != [HIDDEN as i32, QA, QB, SCALE] {
            return Err("重みファイルの大きさか倍率が、このエンジンと違います".into());
        }
        let row = |r: usize| -> Row {
            std::array::from_fn(|i| {
                let at = 24 + (r * HIDDEN + i) * 2;
                i16::from_le_bytes([data[at], data[at + 1]])
            })
        };
        Ok(Network {
            features: (0..768).map(row).collect(),
            bias: row(768),
            out: [row(769), row(770)],
            out_bias: int(data.len() - 4),
        })
    }

    /// 手番側から見た評価値。差分更新を使わず、最初から計算する。
    pub fn evaluate(&self, p: &Position) -> i32 {
        let mut acc = [self.bias; 2];
        for sq in Bits(p.occupied()) {
            let index = inputs(p.board[sq as usize] as usize, sq as usize);
            for (a, i) in acc.iter_mut().zip(index) {
                for (x, w) in a.iter_mut().zip(&self.features[i]) {
                    *x += w;
                }
            }
        }
        let us = p.stm as usize;
        self.output(&acc[us], &acc[us ^ 1])
    }

    fn output(&self, own: &Row, other: &Row) -> i32 {
        let side = |acc: &Row, weights: &Row| -> i32 {
            // v * w は書き出し時の検査で16ビットに収まることが分かっている
            acc.iter().zip(weights).map(|(&x, &w)| {
                let v = x.clamp(0, QA as i16);
                (v * w) as i32 * v as i32
            }).sum()
        };
        let sum = side(own, &self.out[0]) + side(other, &self.out[1]);
        ((sum / QA + self.out_bias) as i64 * SCALE as i64 / (QA * QB) as i64) as i32
    }
}
