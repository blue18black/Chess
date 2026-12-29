//! 手作りの評価関数。駒の点数と位置の点数を、序盤用と終盤用で混ぜ合わせる。
//! 点数はすべて自作の式で決めたもの（単位はセンチポーン）。
use crate::bitboard::Bits;
use crate::position::*;

const MATERIAL: [[i32; 6]; 2] = [[90, 330, 340, 480, 980, 0], [110, 300, 320, 530, 980, 0]];
const PHASE: [i32; 6] = [0, 1, 1, 2, 4, 0];
const MAX_PHASE: i32 = 24;
const TEMPO: i32 = 10;

/// 白から見た、駒の点数＋位置の点数。[序盤/終盤][駒種][マス]
static TABLE: [[[i32; 64]; 6]; 2] = build();

const fn build() -> [[[i32; 64]; 6]; 2] {
    let mut t = [[[0; 64]; 6]; 2];
    let mut stage = 0;
    while stage < 2 {
        let mut kind = 0;
        while kind < 6 {
            let mut sq = 0;
            while sq < 64 {
                t[stage][kind][sq] = MATERIAL[stage][kind] + place(stage == 1, kind, sq % 8, sq / 8);
                sq += 1;
            }
            kind += 1;
        }
        stage += 1;
    }
    t
}

const fn place(endgame: bool, kind: usize, file: usize, rank: usize) -> i32 {
    let (f, r) = (file as i32, rank as i32);
    // 中央4マスが0、隅が6
    let edge = ((2 * f - 7).abs() + (2 * r - 7).abs()) / 2 - 1;
    match (kind, endgame) {
        (PAWN, false) => {
            const ADVANCE: [i32; 8] = [0, 0, 3, 8, 18, 40, 70, 0];
            const CENTER: [i32; 8] = [0, -18, 6, 18, 12, 5, 0, 0];
            const WING: [i32; 8] = [0, 0, 0, 8, 6, 0, 0, 0];
            ADVANCE[rank]
                + match file {
                    3 | 4 => CENTER[rank],
                    2 | 5 => WING[rank],
                    _ => 0,
                }
        }
        (PAWN, true) => {
            const ADVANCE: [i32; 8] = [0, 0, 5, 15, 35, 65, 110, 0];
            ADVANCE[rank]
        }
        (KNIGHT, false) => 20 - 10 * edge + if r == 4 || r == 5 { 8 } else { 0 },
        (KNIGHT, true) => 12 - 8 * edge,
        (BISHOP, false) => {
            let fianchetto = r == 1 && (f == 1 || f == 6);
            12 - 5 * edge - if r == 0 { 6 } else { 0 } + if fianchetto { 20 } else { 0 }
        }
        (BISHOP, true) => 6 - 4 * edge,
        (ROOK, false) => {
            const FILES: [i32; 8] = [-4, 0, 4, 8, 8, 4, 0, -4];
            FILES[file] + if r == 6 { 20 } else { 0 }
        }
        (ROOK, true) => {
            if r == 6 {
                15
            } else {
                0
            }
        }
        (QUEEN, false) => 4 - 2 * edge,
        (QUEEN, true) => 18 - 8 * edge,
        (_, false) => {
            const HOME: [i32; 8] = [25, 32, 12, -8, 0, -6, 34, 25];
            match r {
                0 => HOME[file],
                1 => HOME[file] - 25,
                _ => -40 - 15 * (r - 2),
            }
        }
        (_, true) => 25 - 12 * edge,
    }
}

/// 手番側から見た評価値。
pub fn evaluate(p: &Position) -> i32 {
    let (mut mg, mut eg, mut phase) = (0, 0, 0);
    for sq in Bits(p.occupied()) {
        let pc = p.board[sq as usize] as usize;
        let kind = pc % 6;
        // 黒は盤を上下に反転して同じ表を使う
        let (s, sign) = if pc < 6 { (sq as usize, 1) } else { (sq as usize ^ 56, -1) };
        mg += sign * TABLE[0][kind][s];
        eg += sign * TABLE[1][kind][s];
        phase += PHASE[kind];
    }
    let phase = phase.min(MAX_PHASE);
    let white = (mg * phase + eg * (MAX_PHASE - phase)) / MAX_PHASE;
    (if p.stm == 0 { white } else { -white }) + TEMPO
}
