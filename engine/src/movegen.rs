//! 合法手生成。ピンとチェックを先に調べ、合法手だけを直接作る。
use crate::bitboard::*;
use crate::position::*;

pub struct MoveList {
    moves: [Move; 256],
    len: usize,
}

impl MoveList {
    #[inline(always)]
    pub fn new() -> MoveList {
        MoveList { moves: [Move::NONE; 256], len: 0 }
    }
    #[inline(always)]
    pub fn push(&mut self, m: Move) {
        self.moves[self.len] = m;
        self.len += 1;
    }
}
impl Default for MoveList {
    fn default() -> Self {
        Self::new()
    }
}
impl std::ops::Deref for MoveList {
    type Target = [Move];
    fn deref(&self) -> &[Move] {
        &self.moves[..self.len]
    }
}
impl std::ops::DerefMut for MoveList {
    fn deref_mut(&mut self) -> &mut [Move] {
        &mut self.moves[..self.len]
    }
}

#[inline(always)]
fn push_pawn(list: &mut MoveList, from: u8, to: u8) {
    if to >> 3 == 0 || to >> 3 == 7 {
        for kind in [QUEEN, KNIGHT, ROOK, BISHOP] {
            list.push(Move::promotion(from, to, kind));
        }
    } else {
        list.push(Move::new(from, to, Move::NORMAL));
    }
}

impl Position {
    pub fn legal_moves(&self) -> MoveList {
        self.generate::<false>()
    }

    /// 駒取りと昇格だけの合法手（静止探索用）。
    pub fn tactical_moves(&self) -> MoveList {
        self.generate::<true>()
    }

    fn generate<const TACTICAL: bool>(&self) -> MoveList {
        let mut list = MoveList::new();
        let us = self.stm as usize;
        let them = us ^ 1;
        let (own, enemy) = (self.by_color[us], self.by_color[them]);
        let occ = own | enemy;
        let ksq = self.king_sq(us);
        let checkers = self.attackers_to(ksq, occ) & enemy;

        // キングを外した盤で調べる（スライド駒の利きの奥へ逃げる手を除くため）
        let safe = |to: u8| self.attackers_to(to, occ ^ bb(ksq)) & enemy == 0;
        let wanted = if TACTICAL { enemy } else { !own };
        for to in Bits(king_attacks(ksq) & wanted) {
            if safe(to) {
                list.push(Move::new(ksq, to, Move::NORMAL));
            }
        }
        if checkers.count_ones() > 1 {
            return list;
        }
        // チェック中は、チェックしている駒を取るか間に入る手だけ
        let target = if checkers != 0 {
            between(ksq, checkers.trailing_zeros() as u8) | checkers
        } else {
            !0
        };

        let t = &self.by_type;
        let snipers = enemy
            & ((rook_attacks(ksq, 0) & (t[ROOK] | t[QUEEN]))
                | (bishop_attacks(ksq, 0) & (t[BISHOP] | t[QUEEN])));
        let mut pinned = 0;
        for s in Bits(snipers) {
            let b = between(ksq, s) & occ;
            if b.count_ones() == 1 {
                pinned |= b & own;
            }
        }
        let allowed = |from: u8| if pinned & bb(from) != 0 { line(ksq, from) } else { !0 };

        for kind in [KNIGHT, BISHOP, ROOK, QUEEN] {
            for from in Bits(own & t[kind]) {
                let att = match kind {
                    KNIGHT => knight_attacks(from),
                    BISHOP => bishop_attacks(from, occ),
                    ROOK => rook_attacks(from, occ),
                    _ => bishop_attacks(from, occ) | rook_attacks(from, occ),
                };
                for to in Bits(att & wanted & target & allowed(from)) {
                    list.push(Move::new(from, to, Move::NORMAL));
                }
            }
        }

        let (up, start_rank) = if us == WHITE { (8i8, 1) } else { (-8, 6) };
        for from in Bits(own & t[PAWN]) {
            let ok = target & allowed(from);
            let one = from.wrapping_add_signed(up);
            if occ & bb(one) == 0 && (!TACTICAL || one >> 3 == 0 || one >> 3 == 7) {
                if ok & bb(one) != 0 {
                    push_pawn(&mut list, from, one);
                }
                if from >> 3 == start_rank {
                    let two = one.wrapping_add_signed(up);
                    if occ & bb(two) == 0 && ok & bb(two) != 0 {
                        list.push(Move::new(from, two, Move::NORMAL));
                    }
                }
            }
            for to in Bits(pawn_attacks(us, from) & enemy & ok) {
                push_pawn(&mut list, from, to);
            }
        }
        if self.ep != NO_SQUARE {
            for from in Bits(pawn_attacks(them, self.ep) & own & t[PAWN]) {
                if self.ep_is_legal(from, self.ep) {
                    list.push(Move::new(from, self.ep, Move::EN_PASSANT));
                }
            }
        }

        if !TACTICAL && checkers == 0 {
            let (k_side, q_side) = if us == WHITE { (WK, WQ) } else { (BK, BQ) };
            if self.castling & k_side != 0
                && occ & (bb(ksq + 1) | bb(ksq + 2)) == 0
                && safe(ksq + 1)
                && safe(ksq + 2)
            {
                list.push(Move::new(ksq, ksq + 2, Move::CASTLING));
            }
            if self.castling & q_side != 0
                && occ & (bb(ksq - 1) | bb(ksq - 2) | bb(ksq - 3)) == 0
                && safe(ksq - 1)
                && safe(ksq - 2)
            {
                list.push(Move::new(ksq, ksq - 2, Move::CASTLING));
            }
        }
        list
    }

    /// UCI形式の文字列を、この局面の合法手として読む。
    pub fn parse_move(&self, s: &str) -> Option<Move> {
        self.legal_moves().iter().copied().find(|m| m.to_string() == s)
    }
}

/// 深さ `depth` までの手順の数。
pub fn perft(p: &Position, depth: u32) -> u64 {
    if depth == 0 {
        return 1;
    }
    let moves = p.legal_moves();
    if depth == 1 {
        return moves.len() as u64;
    }
    moves.iter().map(|&m| perft(&p.make_move(m), depth - 1)).sum()
}
