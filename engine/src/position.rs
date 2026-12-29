//! 局面の表現、FEN、着手。着手は局面をコピーして新しい局面を返す方式。
use crate::bitboard::*;
use std::fmt;

pub const WHITE: usize = 0;
pub const BLACK: usize = 1;

pub const PAWN: usize = 0;
pub const KNIGHT: usize = 1;
pub const BISHOP: usize = 2;
pub const ROOK: usize = 3;
pub const QUEEN: usize = 4;
pub const KING: usize = 5;

pub const NO_PIECE: u8 = 12;
pub const NO_SQUARE: u8 = 64;

/// キャスリング権のビット
pub const WK: u8 = 1;
pub const WQ: u8 = 2;
pub const BK: u8 = 4;
pub const BQ: u8 = 8;

pub const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
const PIECE_CHARS: &[u8; 12] = b"PNBRQKpnbrqk";

/// 手。下位から from(6) to(6) 種類(2) 昇格駒(2)。
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug, Hash)]
pub struct Move(pub u16);

impl Move {
    pub const NONE: Move = Move(0);
    pub const NORMAL: u16 = 0;
    pub const PROMOTION: u16 = 1;
    pub const EN_PASSANT: u16 = 2;
    pub const CASTLING: u16 = 3;

    #[inline(always)]
    pub fn new(from: u8, to: u8, kind: u16) -> Move {
        Move(from as u16 | (to as u16) << 6 | kind << 12)
    }
    #[inline(always)]
    pub fn promotion(from: u8, to: u8, piece: usize) -> Move {
        Move(from as u16 | (to as u16) << 6 | Self::PROMOTION << 12 | ((piece - KNIGHT) as u16) << 14)
    }
    #[inline(always)]
    pub fn from(self) -> u8 {
        (self.0 & 63) as u8
    }
    #[inline(always)]
    pub fn to(self) -> u8 {
        (self.0 >> 6 & 63) as u8
    }
    #[inline(always)]
    pub fn kind(self) -> u16 {
        self.0 >> 12 & 3
    }
    /// 昇格先の駒種。昇格でなければ None。
    #[inline(always)]
    pub fn promoted(self) -> Option<usize> {
        (self.kind() == Self::PROMOTION).then_some((self.0 >> 14) as usize + KNIGHT)
    }
}

pub fn square_name(sq: u8) -> String {
    format!("{}{}", (b'a' + (sq & 7)) as char, (b'1' + (sq >> 3)) as char)
}

pub fn parse_square(s: &str) -> Option<u8> {
    match s.as_bytes() {
        [f @ b'a'..=b'h', r @ b'1'..=b'8'] => Some((r - b'1') * 8 + (f - b'a')),
        _ => None,
    }
}

/// UCI形式（例: e2e4, e7e8q）
impl fmt::Display for Move {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if *self == Move::NONE {
            return f.write_str("0000");
        }
        write!(f, "{}{}", square_name(self.from()), square_name(self.to()))?;
        if let Some(p) = self.promoted() {
            write!(f, "{}", PIECE_CHARS[p + 6] as char)?;
        }
        Ok(())
    }
}

struct Zobrist {
    piece: [[u64; 64]; 12],
    castling: [u64; 16],
    ep_file: [u64; 8],
    black: u64,
}

const fn zobrist() -> Zobrist {
    const fn mix(n: u64) -> u64 {
        let mut z = n.wrapping_add(1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    let mut z = Zobrist { piece: [[0; 64]; 12], castling: [0; 16], ep_file: [0; 8], black: mix(900) };
    let mut i = 0;
    while i < 768 {
        z.piece[i / 64][i % 64] = mix(i as u64);
        i += 1;
    }
    i = 0;
    while i < 16 {
        z.castling[i] = mix(800 + i as u64);
        i += 1;
    }
    i = 0;
    while i < 8 {
        z.ep_file[i] = mix(850 + i as u64);
        i += 1;
    }
    z
}

static ZOBRIST: Zobrist = zobrist();

/// そのマスから/へ駒が動いたときに残るキャスリング権
const CASTLING_KEEP: [u8; 64] = {
    let mut k = [15u8; 64];
    k[0] = !WQ & 15;
    k[4] = !(WK | WQ) & 15;
    k[7] = !WK & 15;
    k[56] = !BQ & 15;
    k[60] = !(BK | BQ) & 15;
    k[63] = !BK & 15;
    k
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Position {
    pub by_type: [Bitboard; 6],
    pub by_color: [Bitboard; 2],
    /// 色×6+駒種。空きマスは NO_PIECE。
    pub board: [u8; 64],
    pub hash: u64,
    pub halfmove: u16,
    pub fullmove: u16,
    pub stm: u8,
    pub castling: u8,
    /// 合法なアンパッサンが実際にできるときだけ設定する（千日手の判定に必要）。
    pub ep: u8,
}

impl Position {
    pub fn start() -> Position {
        Position::from_fen(START_FEN).unwrap()
    }

    pub fn from_fen(fen: &str) -> Result<Position, String> {
        let mut parts = fen.split_whitespace();
        let mut p = Position {
            by_type: [0; 6],
            by_color: [0; 2],
            board: [NO_PIECE; 64],
            hash: 0,
            halfmove: 0,
            fullmove: 1,
            stm: 0,
            castling: 0,
            ep: NO_SQUARE,
        };
        let ranks: Vec<&str> = parts.next().ok_or("FENが空です")?.split('/').collect();
        if ranks.len() != 8 {
            return Err("FENの段の数が8ではありません".into());
        }
        for (i, row) in ranks.iter().enumerate() {
            let mut file = 0u8;
            for c in row.bytes() {
                if (b'1'..=b'8').contains(&c) {
                    file += c - b'0';
                } else {
                    let pc = PIECE_CHARS.iter().position(|&x| x == c).ok_or("FENに不明な駒があります")?;
                    if file > 7 {
                        return Err("FENの段が長すぎます".into());
                    }
                    p.put(pc as u8, (7 - i as u8) * 8 + file);
                    file += 1;
                }
            }
            if file != 8 {
                return Err("FENの段の長さが8ではありません".into());
            }
        }
        p.stm = match parts.next().unwrap_or("w") {
            "w" => 0,
            "b" => 1,
            _ => return Err("FENの手番が不正です".into()),
        };
        for c in parts.next().unwrap_or("-").chars() {
            // 王とルークが元の位置にいない権利は無視する
            let (flag, k, r, color) = match c {
                'K' => (WK, 4, 7, 0u8),
                'Q' => (WQ, 4, 0, 0),
                'k' => (BK, 60, 63, 1),
                'q' => (BQ, 60, 56, 1),
                '-' => continue,
                _ => return Err("FENのキャスリング権が不正です".into()),
            };
            if p.board[k] == color * 6 + KING as u8 && p.board[r] == color * 6 + ROOK as u8 {
                p.castling |= flag;
            }
        }
        let ep = parts.next().unwrap_or("-");
        p.halfmove = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        p.fullmove = parts.next().and_then(|s| s.parse().ok()).unwrap_or(1).max(1);

        for c in [WHITE, BLACK] {
            if p.pieces(c, KING).count_ones() != 1 {
                return Err("キングは各色1つ必要です".into());
            }
        }
        if p.by_type[PAWN] & (RANK_1 | RANK_1 << 56) != 0 {
            return Err("1段目か8段目にポーンがあります".into());
        }
        let them = p.stm as usize ^ 1;
        if p.attackers_to(p.king_sq(them), p.occupied()) & p.by_color[them ^ 1] != 0 {
            return Err("手番でない側のキングがチェックされています".into());
        }
        if ep != "-" {
            let sq = parse_square(ep).ok_or("FENのアンパッサンが不正です")?;
            let (rank, pushed) = if p.stm == 0 { (5, sq.wrapping_sub(8)) } else { (2, sq + 8) };
            if sq >> 3 == rank
                && p.board[sq as usize] == NO_PIECE
                && p.board[pushed as usize] == (them * 6 + PAWN) as u8
                && p.ep_capture_exists(sq)
            {
                p.ep = sq;
            }
        }
        p.hash = p.compute_hash();
        Ok(p)
    }

    pub fn fen(&self) -> String {
        let mut s = String::new();
        for r in (0..8).rev() {
            let mut empty = 0;
            for f in 0..8 {
                let pc = self.board[r * 8 + f];
                if pc == NO_PIECE {
                    empty += 1;
                    continue;
                }
                if empty > 0 {
                    s += &empty.to_string();
                    empty = 0;
                }
                s.push(PIECE_CHARS[pc as usize] as char);
            }
            if empty > 0 {
                s += &empty.to_string();
            }
            if r > 0 {
                s.push('/');
            }
        }
        s += if self.stm == 0 { " w " } else { " b " };
        if self.castling == 0 {
            s.push('-');
        }
        for (flag, c) in [(WK, 'K'), (WQ, 'Q'), (BK, 'k'), (BQ, 'q')] {
            if self.castling & flag != 0 {
                s.push(c);
            }
        }
        let ep = if self.ep == NO_SQUARE { "-".into() } else { square_name(self.ep) };
        format!("{s} {ep} {} {}", self.halfmove, self.fullmove)
    }

    pub fn compute_hash(&self) -> u64 {
        let mut h = ZOBRIST.castling[self.castling as usize];
        for (sq, &pc) in self.board.iter().enumerate() {
            if pc != NO_PIECE {
                h ^= ZOBRIST.piece[pc as usize][sq];
            }
        }
        if self.ep != NO_SQUARE {
            h ^= ZOBRIST.ep_file[(self.ep & 7) as usize];
        }
        if self.stm == 1 {
            h ^= ZOBRIST.black;
        }
        h
    }

    #[inline(always)]
    pub fn occupied(&self) -> Bitboard {
        self.by_color[0] | self.by_color[1]
    }
    #[inline(always)]
    pub fn pieces(&self, color: usize, kind: usize) -> Bitboard {
        self.by_color[color] & self.by_type[kind]
    }
    #[inline(always)]
    pub fn king_sq(&self, color: usize) -> u8 {
        self.pieces(color, KING).trailing_zeros() as u8
    }

    /// `sq` に利いている両色の駒。
    #[inline(always)]
    pub fn attackers_to(&self, sq: u8, occ: Bitboard) -> Bitboard {
        let t = &self.by_type;
        (pawn_attacks(BLACK, sq) & self.pieces(WHITE, PAWN))
            | (pawn_attacks(WHITE, sq) & self.pieces(BLACK, PAWN))
            | (knight_attacks(sq) & t[KNIGHT])
            | (king_attacks(sq) & t[KING])
            | (rook_attacks(sq, occ) & (t[ROOK] | t[QUEEN]))
            | (bishop_attacks(sq, occ) & (t[BISHOP] | t[QUEEN]))
    }

    /// 手番側のキングをチェックしている駒。
    #[inline(always)]
    pub fn checkers(&self) -> Bitboard {
        let us = self.stm as usize;
        self.attackers_to(self.king_sq(us), self.occupied()) & self.by_color[us ^ 1]
    }
    pub fn in_check(&self) -> bool {
        self.checkers() != 0
    }

    #[inline(always)]
    fn put(&mut self, pc: u8, sq: u8) {
        self.board[sq as usize] = pc;
        self.by_type[(pc % 6) as usize] |= bb(sq);
        self.by_color[(pc / 6) as usize] |= bb(sq);
        self.hash ^= ZOBRIST.piece[pc as usize][sq as usize];
    }
    #[inline(always)]
    fn take(&mut self, sq: u8) -> u8 {
        let pc = self.board[sq as usize];
        self.board[sq as usize] = NO_PIECE;
        self.by_type[(pc % 6) as usize] ^= bb(sq);
        self.by_color[(pc / 6) as usize] ^= bb(sq);
        self.hash ^= ZOBRIST.piece[pc as usize][sq as usize];
        pc
    }

    /// `from` のポーンが `ep` へアンパッサンしたとき、自分のキングが安全か。
    pub(crate) fn ep_is_legal(&self, from: u8, ep: u8) -> bool {
        let us = self.stm as usize;
        let captured = bb(ep ^ 8);
        let occ = (self.occupied() ^ bb(from) ^ captured) | bb(ep);
        self.attackers_to(self.king_sq(us), occ) & self.by_color[us ^ 1] & !captured == 0
    }
    fn ep_capture_exists(&self, ep: u8) -> bool {
        let us = self.stm as usize;
        Bits(pawn_attacks(us ^ 1, ep) & self.pieces(us, PAWN)).any(|from| self.ep_is_legal(from, ep))
    }

    /// 合法手 `m` を指した後の局面。
    pub fn make_move(&self, m: Move) -> Position {
        let mut p = *self;
        let us = self.stm as usize;
        let (from, to) = (m.from(), m.to());
        p.halfmove += 1;
        p.fullmove += us as u16;
        if p.ep != NO_SQUARE {
            p.hash ^= ZOBRIST.ep_file[(p.ep & 7) as usize];
            p.ep = NO_SQUARE;
        }
        if p.board[to as usize] != NO_PIECE {
            p.take(to);
            p.halfmove = 0;
        }
        let pc = p.take(from);
        p.put(m.promoted().map_or(pc, |k| (us * 6 + k) as u8), to);
        match m.kind() {
            Move::EN_PASSANT => {
                p.take(to ^ 8);
            }
            Move::CASTLING => {
                let (rf, rt) = if to > from { (to + 1, to - 1) } else { (to - 2, to + 1) };
                let rook = p.take(rf);
                p.put(rook, rt);
            }
            _ => {}
        }
        let keep = CASTLING_KEEP[from as usize] & CASTLING_KEEP[to as usize];
        if p.castling & !keep != 0 {
            p.hash ^= ZOBRIST.castling[p.castling as usize];
            p.castling &= keep;
            p.hash ^= ZOBRIST.castling[p.castling as usize];
        }
        p.stm ^= 1;
        p.hash ^= ZOBRIST.black;
        if pc as usize % 6 == PAWN {
            p.halfmove = 0;
            if from.abs_diff(to) == 16 {
                let ep = (from + to) / 2;
                if p.ep_capture_exists(ep) {
                    p.ep = ep;
                    p.hash ^= ZOBRIST.ep_file[(ep & 7) as usize];
                }
            }
        }
        p
    }

    /// 駒不足（どう指してもチェックメイトできない）:
    /// K対K、K+小駒1つ対K、残りがすべて同じ色のマスのビショップだけ。
    pub fn insufficient_material(&self) -> bool {
        let t = &self.by_type;
        if t[PAWN] | t[ROOK] | t[QUEEN] != 0 {
            return false;
        }
        if t[KNIGHT] != 0 {
            return t[KNIGHT].count_ones() == 1 && t[BISHOP] == 0;
        }
        t[BISHOP] & DARK_SQUARES == 0 || t[BISHOP] & !DARK_SQUARES == 0
    }
}
