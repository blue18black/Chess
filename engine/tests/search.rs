//! 評価と探索の検証。
use chess_engine::{eval::evaluate, game::Game, nnue::*, position::*, search::*};

fn position(fen: &str) -> Position {
    Position::from_fen(fen).unwrap()
}
fn search(game: &Game, limits: Limits) -> SearchResult {
    Searcher::new(16).search(game, &limits, &mut |_| {})
}
fn depth(d: i32) -> Limits {
    Limits { depth: Some(d), ..Default::default() }
}

/// 決まった乱数で指し進めた局面を集める。
fn random_positions(games: usize) -> Vec<Position> {
    let mut x = 0x1234_5678_9abc_def1u64;
    let mut out = Vec::new();
    for _ in 0..games {
        let mut p = Position::start();
        for _ in 0..120 {
            let moves = p.legal_moves();
            if moves.is_empty() {
                break;
            }
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            p = p.make_move(moves[(x >> 32) as usize % moves.len()]);
            out.push(p);
        }
    }
    out
}

/// 白黒と上下を入れ替えた局面。
fn mirror(p: &Position) -> Position {
    let fen = p.fen();
    let f: Vec<&str> = fen.split(' ').collect();
    let swap = |s: &str| -> String {
        s.chars().map(|c| if c.is_lowercase() { c.to_ascii_uppercase() } else { c.to_ascii_lowercase() }).collect()
    };
    let board: Vec<String> = f[0].split('/').rev().map(swap).collect();
    let stm = if f[1] == "w" { "b" } else { "w" };
    position(&format!("{} {stm} {} - {} {}", board.join("/"), swap(f[2]), f[4], f[5]))
}

#[test]
fn evaluation_is_symmetric() {
    for p in random_positions(50) {
        assert_eq!(evaluate(&p), evaluate(&mirror(&p)), "{}", p.fen());
    }
}

#[test]
fn incremental_nnue_equals_full() {
    let net = Network::builtin();
    let mut e = Evaluator::new(net.clone(), 40);
    // 1手ずつ進む並び（駒取り・昇格・キャスリングを含む）と、無関係な局面に飛ぶ並びの両方
    let line = random_positions(300);
    for (i, p) in line.iter().enumerate() {
        assert_eq!(e.evaluate(p, i % 40), net.evaluate(p), "{}", p.fen());
    }
    for i in 0..line.len() {
        let p = &line[i * 7919 % line.len()];
        assert_eq!(e.evaluate(p, i * 31 % 40), net.evaluate(p), "{}", p.fen());
    }
}

#[test]
fn nnue_is_symmetric() {
    let net = Network::builtin();
    for p in random_positions(50) {
        assert_eq!(net.evaluate(&p), net.evaluate(&mirror(&p)), "{}", p.fen());
    }
}

#[test]
fn tactical_moves_are_the_captures_and_promotions() {
    for p in random_positions(300) {
        let mut all: Vec<String> = p
            .legal_moves()
            .iter()
            .filter(|m| {
                p.board[m.to() as usize] != NO_PIECE || matches!(m.kind(), Move::PROMOTION | Move::EN_PASSANT)
            })
            .map(Move::to_string)
            .collect();
        let mut some: Vec<String> = p.tactical_moves().iter().map(Move::to_string).collect();
        all.sort();
        some.sort();
        assert_eq!(all, some, "{}", p.fen());
    }
}

#[test]
fn finds_mates() {
    for (fen, d, mate, best) in [
        ("6k1/5ppp/8/8/8/8/5PPP/3R2K1 w - - 0 1", 3, 1, Some("d1d8")),
        ("3r2k1/5ppp/8/8/8/8/5PPP/6K1 b - - 0 1", 3, 1, Some("d8d1")),
        // ルーク2つの階段メイト
        ("7k/8/8/8/8/8/R7/1R4K1 w - - 0 1", 5, 2, None),
        // 窒息メイト: Qg8+ Rxg8 Nf7#
        ("r6k/6pp/7N/8/8/1Q6/6PP/6K1 w - - 0 1", 5, 2, Some("b3g8")),
    ] {
        let r = search(&Game::new(position(fen)), depth(d));
        assert_eq!(mate_in(r.score), Some(mate), "{fen}");
        if let Some(b) = best {
            assert_eq!(r.best.to_string(), b, "{fen}");
        }
        // 読み筋どおりに指すと本当に詰む
        let mut p = position(fen);
        for &m in &r.pv {
            assert!(p.parse_move(&m.to_string()).is_some());
            p = p.make_move(m);
        }
        assert!(p.legal_moves().is_empty() && p.in_check(), "{fen}");
    }
}

#[test]
fn game_over_has_no_move() {
    let r = search(&Game::new(position("7k/6Q1/6K1/8/8/8/8/8 b - - 0 1")), depth(3));
    assert_eq!(r.best, Move::NONE);
}

#[test]
fn draw_rules_affect_the_score() {
    // 次の手で50手ルールが成立するので、クイーン得でも引き分け
    let r = search(&Game::new(position("7k/8/8/8/8/8/8/KQ6 w - - 99 100")), depth(4));
    assert_eq!(r.score, 0);
    // 同じ局面でも手数に余裕があれば勝勢
    let r = search(&Game::new(position("7k/8/8/8/8/8/8/KQ6 w - - 0 100")), depth(4));
    assert!(r.score > 500);
    // 大差で負けている側は、連続チェックで引き分けに逃げる
    let r = search(&Game::new(position("6k1/5p1p/8/8/8/1q6/r2Q4/7K w - - 0 1")), depth(8));
    // Qg5+ からでも Qd8+ からでも千日手にできる
    assert_eq!(r.score, 0);
    assert!(["d2g5", "d2d8"].contains(&r.best.to_string().as_str()));
}

#[test]
fn same_input_gives_same_result() {
    let g = Game::new(Position::start());
    let l = Limits { nodes: Some(50_000), ..Default::default() };
    let (a, b) = (search(&g, l.clone()), search(&g, l));
    assert_eq!((a.best, a.score, a.nodes, a.pv), (b.best, b.score, b.nodes, b.pv));
}
