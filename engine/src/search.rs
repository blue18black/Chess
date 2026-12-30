//! 探索。反復深化 + アルファベータ（PVS）+ 静止探索。
use crate::clock::Clock;
use crate::eval;
use crate::game::Game;
use crate::movegen::MoveList;
use crate::nnue::{Evaluator, Network};
use crate::position::*;
use crate::tt::{Bound, Table};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub const MAX_PLY: usize = 128;
pub const INFINITE: i32 = 32_001;
pub const MATE: i32 = 32_000;
/// これ以上なら詰みを見つけた点数
pub const MATE_BOUND: i32 = MATE - 2 * MAX_PLY as i32;
const DRAW: i32 = 0;
const HISTORY_MAX: i32 = 16_384;

/// 探索の制限。None は無制限。
#[derive(Clone, Default, Debug)]
pub struct Limits {
    pub depth: Option<i32>,
    pub nodes: Option<u64>,
    /// 1手の時間（ミリ秒）
    pub movetime: Option<u64>,
    /// 手番側の残り時間と加算（ミリ秒）
    pub time: Option<u64>,
    pub inc: u64,
    pub moves_to_go: Option<u64>,
    /// 通信などの遅れに備えて残す時間（ミリ秒）
    pub overhead: u64,
}

impl Limits {
    /// (次の深さに進まない目安, 必ず打ち切る時間)
    fn budget(&self) -> (Option<u64>, Option<u64>) {
        if let Some(t) = self.movetime {
            let hard = t.saturating_sub(self.overhead).max(1);
            return (None, Some(hard));
        }
        let Some(time) = self.time else { return (None, None) };
        let usable = time.saturating_sub(self.overhead).max(1);
        let base = usable / self.moves_to_go.unwrap_or(30).clamp(1, 30) + self.inc * 3 / 4;
        // 残り1手なら次の持ち時間が来るので、多めに使ってよい
        let cap = if self.moves_to_go == Some(1) { usable * 9 / 10 } else { usable / 2 };
        let hard = (base * 3).min(cap).max(1);
        // 次の深さはそれまでの合計より長くかかることが多いので、早めに区切る
        (Some((base * 6 / 10).min(hard)), Some(hard))
    }
}

pub struct Info<'a> {
    pub depth: i32,
    pub seldepth: usize,
    pub score: i32,
    pub nodes: u64,
    pub ms: u64,
    pub hashfull: usize,
    pub pv: &'a [Move],
}

#[derive(Clone, Debug, Default)]
pub struct SearchResult {
    /// 終局していれば Move::NONE
    pub best: Move,
    pub score: i32,
    pub depth: i32,
    pub nodes: u64,
    pub pv: Vec<Move>,
}

/// 詰みの点数なら「あと何手で詰むか」（負けなら負）を返す。
pub fn mate_in(score: i32) -> Option<i32> {
    if score >= MATE_BOUND {
        Some((MATE - score + 1) / 2)
    } else if score <= -MATE_BOUND {
        Some(-(MATE + score) / 2)
    } else {
        None
    }
}

pub struct Searcher {
    pub tt: Table,
    pub stop: Arc<AtomicBool>,
    /// None なら手作りの評価を使う
    nnue: Option<Evaluator>,
    history: Box<[[[i32; 64]; 64]; 2]>,
    killers: [[Move; 2]; MAX_PLY + 1],
    pv: Vec<Vec<Move>>,
    /// 対局開始から探索中の局面までのハッシュ
    keys: Vec<u64>,
    root_len: usize,
    nodes: u64,
    seldepth: usize,
    node_limit: u64,
    hard_ms: u64,
    clock: Clock,
    can_abort: bool,
    aborted: bool,
}

impl Searcher {
    pub fn new(hash_mb: usize) -> Searcher {
        Searcher {
            tt: Table::new(hash_mb),
            stop: Arc::new(AtomicBool::new(false)),
            nnue: Some(Evaluator::new(Network::builtin(), MAX_PLY + 1)),
            history: Box::new([[[0; 64]; 64]; 2]),
            killers: [[Move::NONE; 2]; MAX_PLY + 1],
            pv: (0..=MAX_PLY).map(|_| Vec::with_capacity(MAX_PLY)).collect(),
            keys: Vec::new(),
            root_len: 0,
            nodes: 0,
            seldepth: 0,
            node_limit: u64::MAX,
            hard_ms: u64::MAX,
            clock: Clock::start(),
            can_abort: false,
            aborted: false,
        }
    }

    /// 評価を切り替える。None なら手作りの評価。
    pub fn set_network(&mut self, net: Option<Arc<Network>>) {
        self.nnue = net.map(|n| Evaluator::new(n, MAX_PLY + 1));
        self.new_game();
    }

    fn evaluate(&mut self, pos: &Position, ply: usize) -> i32 {
        match &mut self.nnue {
            // 詰みの点数と紛れないようにする
            Some(e) => e.evaluate(pos, ply).clamp(1 - MATE_BOUND, MATE_BOUND - 1),
            None => eval::evaluate(pos),
        }
    }

    /// 駒の取り合いだけを読んだ点数。静止した局面かどうかを調べるのに使う。
    pub fn quiet_score(&mut self, pos: &Position) -> i32 {
        self.can_abort = false;
        self.aborted = false;
        self.quiesce(pos, 0, -INFINITE, INFINITE)
    }

    /// 新しい対局の前に呼ぶ。
    pub fn new_game(&mut self) {
        self.tt.clear();
        *self.history = [[[0; 64]; 64]; 2];
    }

    /// 止める合図 `stop` は呼び出し側が事前に false に戻しておく。
    pub fn search(
        &mut self,
        game: &Game,
        limits: &Limits,
        on_info: &mut dyn FnMut(&Info),
    ) -> SearchResult {
        self.clock = Clock::start();
        let (soft, hard) = limits.budget();
        self.hard_ms = hard.unwrap_or(u64::MAX);
        self.node_limit = limits.nodes.unwrap_or(u64::MAX);
        self.nodes = 0;
        self.aborted = false;
        self.killers = [[Move::NONE; 2]; MAX_PLY + 1];
        for h in self.history.iter_mut().flatten().flatten() {
            *h /= 2;
        }
        self.keys.clear();
        self.keys.extend_from_slice(&game.history);
        self.root_len = self.keys.len();
        self.tt.new_search();

        let moves = game.pos.legal_moves();
        let mut result = SearchResult::default();
        let Some(&first) = moves.first() else { return result };
        result.best = first;
        result.pv = vec![first];

        let max_depth = limits.depth.unwrap_or(i32::MAX).clamp(1, MAX_PLY as i32 - 1);
        for depth in 1..=max_depth {
            // 深さ1だけは必ず読み切る
            self.can_abort = depth > 1;
            self.seldepth = 0;
            let score = self.aspiration(&game.pos, depth, result.score);
            // 途中で打ち切っても、前回の最善手から読み直しているので、
            // 点数が確定した手があればそれは信頼できる
            if let Some(&m) = self.pv[0].first() {
                result.best = m;
                result.pv = self.pv[0].clone();
            }
            result.nodes = self.nodes;
            if self.aborted {
                break;
            }
            result.score = score;
            result.depth = depth;
            let ms = self.clock.elapsed_ms();
            on_info(&Info {
                depth,
                seldepth: self.seldepth,
                score,
                nodes: self.nodes,
                ms,
                hashfull: self.tt.usage_permille(),
                pv: &result.pv,
            });
            if let Some(soft) = soft {
                let mate_found = score.abs() >= MATE_BOUND && MATE - score.abs() <= depth;
                if ms >= soft || moves.len() == 1 || mate_found {
                    break;
                }
            }
        }
        result
    }

    /// 前回の点数の近くだけを狭い幅で読み、外れたら広げて読み直す。
    fn aspiration(&mut self, pos: &Position, depth: i32, prev: i32) -> i32 {
        let mut delta = 25;
        let (mut alpha, mut beta) = if depth >= 5 {
            ((prev - delta).max(-INFINITE), (prev + delta).min(INFINITE))
        } else {
            (-INFINITE, INFINITE)
        };
        loop {
            let score = self.negamax(pos, depth, 0, alpha, beta);
            if self.aborted {
                return score;
            }
            delta *= 3;
            if score <= alpha && alpha > -INFINITE {
                alpha = if delta > 1000 { -INFINITE } else { (score - delta).max(-INFINITE) };
            } else if score >= beta && beta < INFINITE {
                beta = if delta > 1000 { INFINITE } else { (score + delta).min(INFINITE) };
            } else {
                return score;
            }
        }
    }

    #[inline]
    fn should_abort(&mut self) -> bool {
        if self.can_abort
            && !self.aborted
            && (self.nodes >= self.node_limit
                || (self.nodes & 1023 == 0
                    && (self.stop.load(Ordering::Relaxed)
                        || (self.hard_ms != u64::MAX && self.clock.elapsed_ms() >= self.hard_ms))))
        {
            self.aborted = true;
        }
        self.aborted
    }

    /// 探索中の手順で一度でも同じ局面に戻ったら引き分けとみなす。
    /// 実際の対局ですでに現れた局面は、ルールどおり3回目で引き分け。
    fn is_repetition(&self, pos: &Position) -> bool {
        let last = self.keys.len() - 1;
        let mut seen = 0;
        let mut back = 4;
        while back <= pos.halfmove as usize && back <= last {
            let i = last - back;
            if self.keys[i] == pos.hash {
                seen += 1;
                if i + 1 >= self.root_len || seen == 2 {
                    return true;
                }
            }
            back += 2;
        }
        false
    }

    fn negamax(&mut self, pos: &Position, mut depth: i32, ply: usize, mut alpha: i32, mut beta: i32) -> i32 {
        self.pv[ply].clear();
        let in_check = pos.in_check();
        if in_check {
            depth += 1; // 王手がかかっている局面は1手深く読む
        }
        if depth <= 0 {
            return self.quiesce(pos, ply, alpha, beta);
        }
        self.nodes += 1;
        self.seldepth = self.seldepth.max(ply);
        if self.should_abort() {
            return 0;
        }
        let is_pv = beta - alpha > 1;
        if ply > 0 {
            if pos.insufficient_material() || self.is_repetition(pos) {
                return DRAW;
            }
            if ply >= MAX_PLY - 1 {
                return self.evaluate(pos, ply);
            }
            // すでに見つけた詰みより早く詰ませられないなら読まない
            alpha = alpha.max(-MATE + ply as i32);
            beta = beta.min(MATE - ply as i32 - 1);
            if alpha >= beta {
                return alpha;
            }
        }

        let hit = self.tt.probe(pos.hash, ply);
        let mut tt_move = Move::NONE;
        if let Some(h) = hit {
            tt_move = h.mv;
            // 50手ルールが近いと、保存した点数が当てにならない
            if !is_pv && h.depth >= depth && pos.halfmove < 90 {
                let usable = match h.bound {
                    Bound::Exact => true,
                    Bound::Lower => h.score >= beta,
                    Bound::Upper => h.score <= alpha,
                    Bound::None => false,
                };
                if usable {
                    return h.score;
                }
            }
        }

        let mut moves = pos.legal_moves();
        if moves.is_empty() {
            return if in_check { -MATE + ply as i32 } else { DRAW };
        }
        if ply > 0 && pos.halfmove >= 100 {
            return DRAW;
        }
        let mut scores = self.score_moves(pos, &moves, tt_move, ply);
        let us = pos.stm as usize;
        let original_alpha = alpha;
        let mut best = -INFINITE;
        let mut best_move = Move::NONE;

        for i in 0..moves.len() {
            let m = pick(&mut moves, &mut scores, i);
            let child = pos.make_move(m);
            self.keys.push(child.hash);
            let mut score;
            if i == 0 {
                score = -self.negamax(&child, depth - 1, ply + 1, -beta, -alpha);
            } else {
                // 2手目以降は「最善手を超えないこと」だけを確かめ、超えたら読み直す
                score = -self.negamax(&child, depth - 1, ply + 1, -alpha - 1, -alpha);
                if score > alpha && score < beta {
                    score = -self.negamax(&child, depth - 1, ply + 1, -beta, -alpha);
                }
            }
            self.keys.pop();
            if self.aborted {
                return 0;
            }
            if score > best {
                best = score;
            }
            if score > alpha {
                alpha = score;
                best_move = m;
                let (head, tail) = self.pv.split_at_mut(ply + 1);
                head[ply].clear();
                head[ply].push(m);
                head[ply].extend_from_slice(&tail[0]);
                if score >= beta {
                    if !is_tactical(pos, m) {
                        self.reward_quiet(us, m, &moves[..i], pos, depth, ply);
                    }
                    break;
                }
            }
        }

        let bound = if best >= beta {
            Bound::Lower
        } else if best > original_alpha {
            Bound::Exact
        } else {
            Bound::Upper
        };
        self.tt.store(pos.hash, ply, best_move, best, depth, bound);
        best
    }

    /// 駒の取り合いが落ち着くまで読む。
    fn quiesce(&mut self, pos: &Position, ply: usize, mut alpha: i32, beta: i32) -> i32 {
        self.pv[ply].clear();
        self.nodes += 1;
        self.seldepth = self.seldepth.max(ply);
        if self.should_abort() {
            return 0;
        }
        if pos.insufficient_material() {
            return DRAW;
        }
        if ply >= MAX_PLY - 1 {
            return self.evaluate(pos, ply);
        }
        let in_check = pos.in_check();
        let mut best = -INFINITE;
        let mut moves;
        if in_check {
            moves = pos.legal_moves();
            if moves.is_empty() {
                return -MATE + ply as i32;
            }
        } else {
            // 何も取らずに済ませる選択
            best = self.evaluate(pos, ply);
            if best >= beta {
                return best;
            }
            alpha = alpha.max(best);
            moves = pos.tactical_moves();
        }
        let mut scores = self.score_moves(pos, &moves, Move::NONE, ply);
        for i in 0..moves.len() {
            let m = pick(&mut moves, &mut scores, i);
            if !in_check && m.promoted().is_some_and(|k| k != QUEEN) {
                continue;
            }
            let child = pos.make_move(m);
            let score = -self.quiesce(&child, ply + 1, -beta, -alpha);
            if self.aborted {
                return 0;
            }
            if score > best {
                best = score;
                if score > alpha {
                    alpha = score;
                    if score >= beta {
                        break;
                    }
                }
            }
        }
        best
    }

    /// 良さそうな手ほど大きい点を付ける。
    /// 順番: 置換表の手 > 駒取り・昇格 > キラー手 > 過去に良かった手 > 弱い昇格
    fn score_moves(&self, pos: &Position, moves: &MoveList, tt_move: Move, ply: usize) -> [i32; 256] {
        let mut out = [0; 256];
        let us = pos.stm as usize;
        for (s, &m) in out.iter_mut().zip(moves.iter()) {
            *s = if m == tt_move {
                1 << 30
            } else if m.promoted().is_some_and(|k| k != QUEEN) {
                -(1 << 28)
            } else if is_tactical(pos, m) {
                let victim = match pos.board[m.to() as usize] {
                    NO_PIECE if m.kind() == Move::EN_PASSANT => 1,
                    NO_PIECE => 0,
                    pc => pc as i32 % 6 + 1,
                };
                let attacker = pos.board[m.from() as usize] as i32 % 6;
                let promo = if m.promoted().is_some() { 5 } else { 0 };
                (1 << 28) + (victim + promo) * 16 - attacker
            } else if m == self.killers[ply][0] {
                (1 << 27) + 1
            } else if m == self.killers[ply][1] {
                1 << 27
            } else {
                self.history[us][m.from() as usize][m.to() as usize]
            };
        }
        out
    }

    fn reward_quiet(&mut self, us: usize, m: Move, tried: &[Move], pos: &Position, depth: i32, ply: usize) {
        if self.killers[ply][0] != m {
            self.killers[ply][1] = self.killers[ply][0];
            self.killers[ply][0] = m;
        }
        let bonus = (depth * depth * 8).min(1600);
        let mut update = |m: Move, b: i32| {
            let h = &mut self.history[us][m.from() as usize][m.to() as usize];
            *h += b - *h * b.abs() / HISTORY_MAX;
        };
        update(m, bonus);
        for &q in tried {
            if !is_tactical(pos, q) {
                update(q, -bonus);
            }
        }
    }
}

#[inline(always)]
fn is_tactical(pos: &Position, m: Move) -> bool {
    pos.board[m.to() as usize] != NO_PIECE || matches!(m.kind(), Move::PROMOTION | Move::EN_PASSANT)
}

/// i番目以降で最も点の高い手をi番目に持ってくる。
#[inline(always)]
fn pick(moves: &mut MoveList, scores: &mut [i32; 256], i: usize) -> Move {
    let mut b = i;
    for j in i + 1..moves.len() {
        if scores[j] > scores[b] {
            b = j;
        }
    }
    moves.swap(i, b);
    scores.swap(i, b);
    moves[i]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 枝刈り・並べ替え・置換表を使わない総当たり。静止探索だけ共通。
    fn plain(s: &mut Searcher, pos: &Position, mut depth: i32, ply: usize) -> i32 {
        let in_check = pos.in_check();
        depth += in_check as i32;
        if depth <= 0 {
            return s.quiesce(pos, ply, -INFINITE, INFINITE);
        }
        if ply > 0 && (pos.insufficient_material() || s.is_repetition(pos)) {
            return DRAW;
        }
        let moves = pos.legal_moves();
        if moves.is_empty() {
            return if in_check { -MATE + ply as i32 } else { DRAW };
        }
        if ply > 0 && pos.halfmove >= 100 {
            return DRAW;
        }
        let mut best = -INFINITE;
        for &m in moves.iter() {
            let child = pos.make_move(m);
            s.keys.push(child.hash);
            best = best.max(-plain(s, &child, depth - 1, ply + 1));
            s.keys.pop();
        }
        best
    }

    #[test]
    fn pruning_does_not_change_the_score() {
        for (fen, depth) in [
            (START_FEN, 4),
            ("r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1", 2),
            ("8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1", 4),
            ("8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 97 90", 4),
            ("6k1/5ppp/8/8/8/8/5PPP/3RR1K1 w - - 0 1", 3),
        ] {
            let game = Game::new(Position::from_fen(fen).unwrap());
            let mut a = Searcher::new(16);
            let limits = Limits { depth: Some(depth), ..Default::default() };
            let fast = a.search(&game, &limits, &mut |_| {}).score;
            let mut b = Searcher::new(1);
            b.keys = game.history.clone();
            b.root_len = 1;
            assert_eq!(fast, plain(&mut b, &game.pos, depth, 0), "{fen}");
        }
    }

    #[test]
    fn budget_never_exceeds_the_clock() {
        for time in [1, 5, 20, 50, 100, 1_000, 60_000, 3_600_000] {
            for inc in [0, 10, 1_000, 60_000] {
                for mtg in [None, Some(1), Some(2), Some(40)] {
                    let l = Limits { time: Some(time), inc, moves_to_go: mtg, overhead: 10, ..Default::default() };
                    let (soft, hard) = l.budget();
                    assert!(soft.unwrap() <= hard.unwrap());
                    assert!(hard.unwrap() + 10 < time.max(12), "{l:?} {hard:?}");
                }
            }
        }
    }
}
