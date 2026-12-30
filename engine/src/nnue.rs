//! 学習したニューラルネット（NNUE）の評価。重みは train/train.py が書き出した整数。
//! 768入力 → 256を手番側・相手側の2視点で → 1。活性化は 0〜QA に切ってから2乗。
use crate::bitboard::Bits;
use crate::position::Position;
use std::sync::{Arc, OnceLock};

pub const HIDDEN: usize = 256;
const QA: i32 = 255;
const QB: i32 = 256;
const SCALE: i32 = 400;
const MAGIC: &[u8; 8] = b"CHNNUE01";

/// 速い命令で読めるように64バイト境界にそろえる。
#[derive(Clone, Copy)]
#[repr(C, align(64))]
struct Row([i16; HIDDEN]);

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
    /// 実行ファイルに入れてある重み。
    pub fn builtin() -> Arc<Network> {
        static NET: OnceLock<Arc<Network>> = OnceLock::new();
        NET.get_or_init(|| Arc::new(Network::from_bytes(include_bytes!("../nets/main.nnue")).unwrap())).clone()
    }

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
            Row(std::array::from_fn(|i| {
                let at = 24 + (r * HIDDEN + i) * 2;
                i16::from_le_bytes([data[at], data[at + 1]])
            }))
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
                for (x, w) in a.0.iter_mut().zip(&self.features[i].0) {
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
            acc.0.iter().zip(&weights.0).map(|(&x, &w)| {
                let v = x.clamp(0, QA as i16);
                (v * w) as i32 * v as i32
            }).sum()
        };
        let sum = side(own, &self.out[0]) + side(other, &self.out[1]);
        ((sum / QA + self.out_bias) as i64 * SCALE as i64 / (QA * QB) as i64) as i32
    }
}

/// 途中の値と、それがどの駒の配置のものか。
#[derive(Clone)]
struct Entry {
    acc: [Row; 2],
    by_type: [u64; 6],
    by_color: [u64; 2],
}

impl Entry {
    /// `p` と違っている駒の数（のべ）。
    fn distance(&self, p: &Position) -> u32 {
        let mut n = 0;
        for kind in 0..6 {
            for color in 0..2 {
                n += ((self.by_type[kind] & self.by_color[color]) ^ p.pieces(color, kind)).count_ones();
            }
        }
        n
    }
}

/// 差分更新。手数ごとに途中の値を残し、近い局面との違いだけを足し引きする。
///
/// 土台にした局面の駒の配置と直接比べるので、どの局面を土台にしても結果は最初から計算したものと同じになる。
pub struct Evaluator {
    net: Arc<Network>,
    stack: Vec<Entry>,
}

impl Evaluator {
    pub fn new(net: Arc<Network>, plies: usize) -> Evaluator {
        let empty = Entry { acc: [net.bias; 2], by_type: [0; 6], by_color: [0; 2] };
        Evaluator { net, stack: vec![empty; plies] }
    }

    /// `ply` は探索の開始局面からの手数。近い局面を土台に選ぶためだけに使う。
    pub fn evaluate(&mut self, p: &Position, ply: usize) -> i32 {
        // 1手前の局面か、同じ手数で直前に見た局面の、近いほうから作る
        if ply > 0 && self.stack[ply - 1].distance(p) < self.stack[ply].distance(p) {
            let (head, tail) = self.stack.split_at_mut(ply);
            tail[0].clone_from(&head[ply - 1]);
        }
        self.update(ply, p);
        let us = p.stm as usize;
        let acc = &self.stack[ply].acc;
        self.net.output(&acc[us], &acc[us ^ 1])
    }

    fn update(&mut self, ply: usize, p: &Position) {
        let e = &mut self.stack[ply];
        let (mut gone, mut came) = ([0u16; 32], [0u16; 32]);
        let (mut g, mut c) = (0, 0);
        for color in 0..2 {
            for kind in 0..6 {
                let (old, new) = (e.by_type[kind] & e.by_color[color], p.pieces(color, kind));
                let first = ((color * 6 + kind) * 64) as u16;
                for sq in Bits(old & !new) {
                    gone[g] = first + sq as u16;
                    g += 1;
                }
                for sq in Bits(new & !old) {
                    came[c] = first + sq as u16;
                    c += 1;
                }
            }
        }
        (e.by_type, e.by_color) = (p.by_type, p.by_color);
        let f = &self.net.features;
        for (side, acc) in e.acc.iter_mut().enumerate() {
            let row = |i: u16| &f[inputs(i as usize / 64, i as usize % 64)[side]].0;
            let both = g.min(c);
            for (&x, &y) in gone[..both].iter().zip(&came[..both]) {
                for ((a, s), t) in acc.0.iter_mut().zip(row(x)).zip(row(y)) {
                    *a = a.wrapping_sub(*s).wrapping_add(*t);
                }
            }
            for &x in &gone[both..g] {
                for (a, s) in acc.0.iter_mut().zip(row(x)) {
                    *a = a.wrapping_sub(*s);
                }
            }
            for &y in &came[both..c] {
                for (a, t) in acc.0.iter_mut().zip(row(y)) {
                    *a = a.wrapping_add(*t);
                }
            }
        }
    }
}
