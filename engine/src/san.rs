//! 棋譜の表記（SAN。例: Nf3, exd5, O-O, e8=Q#）
use crate::position::*;

pub fn san(pos: &Position, m: Move) -> String {
    let kind = pos.board[m.from() as usize] as usize % 6;
    let mut s = String::new();
    if m.kind() == Move::CASTLING {
        s += if m.to() > m.from() { "O-O" } else { "O-O-O" };
    } else {
        let from = square_name(m.from());
        let capture = pos.board[m.to() as usize] != NO_PIECE || m.kind() == Move::EN_PASSANT;
        if kind == PAWN {
            if capture {
                s += &from[..1];
            }
        } else {
            s.push(b"PNBRQK"[kind] as char);
            // 同じ種類の別の駒も同じマスへ行けるなら、どちらか分かるように書く
            let moves = pos.legal_moves();
            let rivals = || {
                moves.iter().map(|o| (o.from(), o.to())).filter(|&(f, t)| {
                    t == m.to() && f != m.from() && pos.board[f as usize] == pos.board[m.from() as usize]
                })
            };
            if rivals().next().is_some() {
                let same_file = rivals().any(|(f, _)| f & 7 == m.from() & 7);
                let same_rank = rivals().any(|(f, _)| f >> 3 == m.from() >> 3);
                s += match (same_file, same_rank) {
                    (false, _) => &from[..1],
                    (true, false) => &from[1..],
                    (true, true) => &from,
                };
            }
        }
        if capture {
            s.push('x');
        }
        s += &square_name(m.to());
        if let Some(p) = m.promoted() {
            s.push('=');
            s.push(b"PNBRQK"[p] as char);
        }
    }
    let next = pos.make_move(m);
    if next.in_check() {
        s.push(if next.legal_moves().is_empty() { '#' } else { '+' });
    }
    s
}

/// 続けて指す手順をまとめて表記する。
pub fn san_line(pos: &Position, moves: &[Move]) -> Vec<String> {
    let mut p = *pos;
    moves
        .iter()
        .map(|&m| {
            let s = san(&p, m);
            p = p.make_move(m);
            s
        })
        .collect()
}
