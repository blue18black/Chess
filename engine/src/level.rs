//! 対戦ページの強さ5段階。弱い段階は、浅く読んだ点数に乱数を足して手を選ぶ。
use crate::game::{Game, Outcome};
use crate::search::*;

struct Weak {
    /// 自分の手の後、さらに何手読むか
    depth: i32,
    /// 点数に足す乱数の幅（センチポーン）
    noise: i32,
    /// 何も考えずに指す確率（%）
    blind: u64,
}

const WEAK: [Weak; 3] = [
    Weak { depth: 1, noise: 400, blind: 20 },
    Weak { depth: 1, noise: 150, blind: 0 },
    Weak { depth: 2, noise: 50, blind: 0 },
];
/// 強い段階でも、毎回同じ対局にならないよう最初の数手だけばらつかせる。
const OPENING: Weak = Weak { depth: 4, noise: 25, blind: 0 };
const OPENING_PLIES: usize = 8;
const LEVEL4_NODES: u64 = 50_000;

/// `level` は1〜5。5は `limits` の範囲で全力で読む。
pub fn choose(
    s: &mut Searcher,
    game: &Game,
    level: u8,
    seed: u64,
    limits: &Limits,
    on_info: &mut dyn FnMut(&Info),
) -> SearchResult {
    if level < 5 {
        // 評価値の表示用に深く読んだ結果が残っていると、弱い段階が強くなってしまう
        s.new_game();
    }
    if level <= 3 {
        return noisy(s, game, &WEAK[level.max(1) as usize - 1], seed);
    }
    if game.history.len() <= OPENING_PLIES {
        return noisy(s, game, &OPENING, seed);
    }
    if level == 4 {
        let l = Limits { nodes: Some(LEVEL4_NODES), ..Default::default() };
        return s.search(game, &l, on_info);
    }
    s.search(game, limits, on_info)
}

fn noisy(s: &mut Searcher, game: &Game, w: &Weak, seed: u64) -> SearchResult {
    let mut x = (seed ^ game.pos.hash) | 1;
    let mut rand = |n: u64| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 32) % n
    };
    for _ in 0..4 {
        rand(2); // 似た種から始めても、値が散らばるようにする
    }
    let moves = game.pos.legal_moves();
    let mut out = SearchResult::default();
    if moves.is_empty() {
        return out;
    }
    let blind = rand(100) < w.blind;
    let mut best = i32::MIN;
    for &m in moves.iter() {
        let mut next = game.clone();
        next.play(m);
        let score = match next.outcome() {
            _ if blind => 0,
            Some(Outcome::Checkmate) => MATE - 1,
            Some(_) => 0,
            None => {
                let l = Limits { depth: Some(w.depth), ..Default::default() };
                let r = s.search(&next, &l, &mut |_| {});
                out.nodes += r.nodes;
                -r.score
            }
        };
        let noisy = score + rand(w.noise as u64 + 1) as i32;
        if noisy > best {
            best = noisy;
            out.best = m;
            out.score = score;
        }
    }
    out.depth = w.depth;
    out.pv = vec![out.best];
    out
}
