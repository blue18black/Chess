//! 対局の進行。千日手の判定には過去の局面が必要なので、履歴を持つ。
use crate::position::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    Checkmate,
    Stalemate,
    InsufficientMaterial,
    FiftyMoves,
    Repetition,
}

#[derive(Clone)]
pub struct Game {
    pub pos: Position,
    /// 開始局面から現局面までのハッシュ（現局面を含む）
    pub history: Vec<u64>,
}

impl Game {
    pub fn new(pos: Position) -> Game {
        Game { pos, history: vec![pos.hash] }
    }

    pub fn play(&mut self, m: Move) {
        self.pos = self.pos.make_move(m);
        self.history.push(self.pos.hash);
    }

    /// 現局面が現れた回数（今回を含む）。
    pub fn repetitions(&self) -> usize {
        // ポーンの手か駒取りより前の局面とは一致しない
        let span = self.pos.halfmove as usize + 1;
        self.history.iter().rev().take(span).step_by(2).filter(|&&h| h == self.pos.hash).count()
    }

    /// 終局していればその理由。50手ルールと3回目の同一局面は自動的に引き分けとする。
    pub fn outcome(&self) -> Option<Outcome> {
        if self.pos.legal_moves().is_empty() {
            return Some(if self.pos.in_check() { Outcome::Checkmate } else { Outcome::Stalemate });
        }
        if self.pos.insufficient_material() {
            return Some(Outcome::InsufficientMaterial);
        }
        if self.pos.halfmove >= 100 {
            return Some(Outcome::FiftyMoves);
        }
        (self.repetitions() >= 3).then_some(Outcome::Repetition)
    }
}
