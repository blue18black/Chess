//! ビットボードと利きの表。マスは a1=0, b1=1, ..., h8=63。
use std::sync::LazyLock;

pub type Bitboard = u64;

pub const FILE_A: Bitboard = 0x0101_0101_0101_0101;
pub const RANK_1: Bitboard = 0xff;
pub const DARK_SQUARES: Bitboard = 0xAA55_AA55_AA55_AA55;

#[inline(always)]
pub const fn bb(sq: u8) -> Bitboard {
    1u64 << sq
}

/// 立っているビットのマス番号を順に返す。
pub struct Bits(pub Bitboard);

impl Iterator for Bits {
    type Item = u8;
    #[inline(always)]
    fn next(&mut self) -> Option<u8> {
        if self.0 == 0 {
            return None;
        }
        let s = self.0.trailing_zeros() as u8;
        self.0 &= self.0 - 1;
        Some(s)
    }
}

const ROOK_DIRS: [(i8, i8); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
const BISHOP_DIRS: [(i8, i8); 4] = [(1, 1), (1, -1), (-1, 1), (-1, -1)];

#[derive(Clone, Copy, Default)]
struct Magic {
    mask: u64,
    magic: u64,
    shift: u32,
    offset: u32,
}

struct Tables {
    knight: [Bitboard; 64],
    king: [Bitboard; 64],
    pawn: [[Bitboard; 64]; 2],
    between: [[Bitboard; 64]; 64],
    line: [[Bitboard; 64]; 64],
    rook: [Magic; 64],
    bishop: [Magic; 64],
    slides: Vec<Bitboard>,
}

static TABLES: LazyLock<Box<Tables>> = LazyLock::new(build);

fn offset(sq: u8, df: i8, dr: i8) -> Option<u8> {
    let f = (sq & 7) as i8 + df;
    let r = (sq >> 3) as i8 + dr;
    ((0..8).contains(&f) && (0..8).contains(&r)).then_some((r * 8 + f) as u8)
}

fn slow_slide(sq: u8, occ: Bitboard, dirs: &[(i8, i8)]) -> Bitboard {
    let mut out = 0;
    for &(df, dr) in dirs {
        let mut cur = sq;
        while let Some(n) = offset(cur, df, dr) {
            out |= bb(n);
            if occ & bb(n) != 0 {
                break;
            }
            cur = n;
        }
    }
    out
}

/// 盤の端を除いた、利きに影響するマス。
fn relevant_mask(sq: u8, dirs: &[(i8, i8)]) -> Bitboard {
    let mut out = 0;
    for &(df, dr) in dirs {
        let mut cur = sq;
        while let Some(n) = offset(cur, df, dr) {
            if offset(n, df, dr).is_some() {
                out |= bb(n);
            }
            cur = n;
        }
    }
    out
}

fn build_magics(dirs: &[(i8, i8)], slides: &mut Vec<Bitboard>, seed: &mut u64) -> [Magic; 64] {
    let mut rand = || {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        *seed
    };
    let mut magics = [Magic::default(); 64];
    for sq in 0..64u8 {
        let mask = relevant_mask(sq, dirs);
        let bits = mask.count_ones();
        let size = 1usize << bits;
        let shift = 64 - bits;
        let mut occs = Vec::with_capacity(size);
        let mut atts = Vec::with_capacity(size);
        let mut sub = 0u64;
        loop {
            occs.push(sub);
            atts.push(slow_slide(sq, sub, dirs));
            sub = sub.wrapping_sub(mask) & mask;
            if sub == 0 {
                break;
            }
        }
        let start = slides.len();
        slides.resize(start + size, 0);
        let mut epoch = vec![0u32; size];
        let mut attempt = 0u32;
        let magic = 'search: loop {
            let m = rand() & rand() & rand();
            if (mask.wrapping_mul(m) >> 56).count_ones() < 6 {
                continue;
            }
            attempt += 1;
            for (o, a) in occs.iter().zip(&atts) {
                let i = (o.wrapping_mul(m) >> shift) as usize;
                if epoch[i] != attempt {
                    epoch[i] = attempt;
                    slides[start + i] = *a;
                } else if slides[start + i] != *a {
                    continue 'search;
                }
            }
            break m;
        };
        magics[sq as usize] = Magic { mask, magic, shift, offset: start as u32 };
    }
    magics
}

fn build() -> Box<Tables> {
    let mut t = Box::new(Tables {
        knight: [0; 64],
        king: [0; 64],
        pawn: [[0; 64]; 2],
        between: [[0; 64]; 64],
        line: [[0; 64]; 64],
        rook: [Magic::default(); 64],
        bishop: [Magic::default(); 64],
        slides: Vec::with_capacity(107_648),
    });
    const KNIGHT: [(i8, i8); 8] =
        [(1, 2), (2, 1), (2, -1), (1, -2), (-1, -2), (-2, -1), (-2, 1), (-1, 2)];
    let hop = |sq: u8, steps: &[(i8, i8)]| {
        steps.iter().filter_map(|&(f, r)| offset(sq, f, r)).fold(0, |acc, s| acc | bb(s))
    };
    for sq in 0..64u8 {
        let s = sq as usize;
        t.knight[s] = hop(sq, &KNIGHT);
        t.king[s] = hop(sq, &ROOK_DIRS) | hop(sq, &BISHOP_DIRS);
        t.pawn[0][s] = hop(sq, &[(-1, 1), (1, 1)]);
        t.pawn[1][s] = hop(sq, &[(-1, -1), (1, -1)]);
        for dirs in [&ROOK_DIRS, &BISHOP_DIRS] {
            let reach = slow_slide(sq, 0, dirs);
            for other in Bits(reach) {
                let o = other as usize;
                t.between[s][o] =
                    slow_slide(sq, bb(other), dirs) & slow_slide(other, bb(sq), dirs);
                t.line[s][o] = (reach & slow_slide(other, 0, dirs)) | bb(sq) | bb(other);
            }
        }
    }
    // 直線上以外の交点（ルークの利き同士が別方向で交わるマス）を取り除く
    for a in 0..64u8 {
        for b in Bits(slow_slide(a, 0, &ROOK_DIRS) | slow_slide(a, 0, &BISHOP_DIRS)) {
            let sign = |x: i8| x.signum();
            let df = sign((b & 7) as i8 - (a & 7) as i8);
            let dr = sign((b >> 3) as i8 - (a >> 3) as i8);
            let whole = slow_slide(a, 0, &[(df, dr), (-df, -dr)]) | bb(a);
            t.line[a as usize][b as usize] &= whole;
            t.between[a as usize][b as usize] &= whole;
        }
    }
    let mut slides = std::mem::take(&mut t.slides);
    let mut seed = 0x9E37_79B9_7F4A_7C15;
    t.rook = build_magics(&ROOK_DIRS, &mut slides, &mut seed);
    t.bishop = build_magics(&BISHOP_DIRS, &mut slides, &mut seed);
    t.slides = slides;
    t
}

#[inline(always)]
fn slide(t: &Tables, m: &Magic, occ: Bitboard) -> Bitboard {
    let i = ((occ & m.mask).wrapping_mul(m.magic) >> m.shift) as usize;
    t.slides[m.offset as usize + i]
}

#[inline(always)]
pub fn rook_attacks(sq: u8, occ: Bitboard) -> Bitboard {
    let t = &**TABLES;
    slide(t, &t.rook[sq as usize], occ)
}
#[inline(always)]
pub fn bishop_attacks(sq: u8, occ: Bitboard) -> Bitboard {
    let t = &**TABLES;
    slide(t, &t.bishop[sq as usize], occ)
}
#[inline(always)]
pub fn knight_attacks(sq: u8) -> Bitboard {
    TABLES.knight[sq as usize]
}
#[inline(always)]
pub fn king_attacks(sq: u8) -> Bitboard {
    TABLES.king[sq as usize]
}
/// `color` のポーンが `sq` から取れるマス。
#[inline(always)]
pub fn pawn_attacks(color: usize, sq: u8) -> Bitboard {
    TABLES.pawn[color][sq as usize]
}
/// 2マスの間（両端を含まない）。直線上になければ0。
#[inline(always)]
pub fn between(a: u8, b: u8) -> Bitboard {
    TABLES.between[a as usize][b as usize]
}
/// 2マスを通る直線全体（両端を含む）。直線上になければ0。
#[inline(always)]
pub fn line(a: u8, b: u8) -> Bitboard {
    TABLES.line[a as usize][b as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn magics_match_slow_generation() {
        let mut x = 88172645463325252u64;
        for _ in 0..20_000 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let sq = (x >> 58) as u8;
            let occ = x & x.rotate_left(21);
            assert_eq!(rook_attacks(sq, occ), slow_slide(sq, occ, &ROOK_DIRS));
            assert_eq!(bishop_attacks(sq, occ), slow_slide(sq, occ, &BISHOP_DIRS));
        }
    }

    #[test]
    fn between_and_line() {
        assert_eq!(between(0, 3), bb(1) | bb(2));
        assert_eq!(between(0, 27), bb(9) | bb(18));
        assert_eq!(between(0, 10), 0);
        assert_eq!(line(1, 2), RANK_1);
        assert_eq!(line(8, 24), FILE_A);
        assert_eq!(line(0, 10), 0);
    }
}
