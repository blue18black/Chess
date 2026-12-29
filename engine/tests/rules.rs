//! perftと特殊ルールの検証。
use chess_engine::{
    game::{Game, Outcome},
    movegen::perft,
    position::*,
};

const KIWIPETE: &str = "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1";

fn check(fen: &str, expected: &[u64]) {
    let p = Position::from_fen(fen).unwrap();
    for (i, &n) in expected.iter().enumerate() {
        assert_eq!(perft(&p, i as u32 + 1), n, "深さ{} {fen}", i + 1);
    }
}

#[test]
fn perft_start() {
    check(START_FEN, &[20, 400, 8_902, 197_281, 4_865_609]);
}
#[test]
fn perft_kiwipete() {
    check(KIWIPETE, &[48, 2_039, 97_862, 4_085_603]);
}
#[test]
fn perft_position3() {
    check("8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1", &[14, 191, 2_812, 43_238, 674_624, 11_030_083]);
}
#[test]
fn perft_position4() {
    check("r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1", &[6, 264, 9_467, 422_333]);
}
#[test]
fn perft_position5() {
    check("rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8", &[44, 1_486, 62_379, 2_103_487]);
}
#[test]
fn perft_position6() {
    check(
        "r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10",
        &[46, 2_079, 89_890, 3_894_594],
    );
}

fn game(fen: &str, moves: &str) -> Game {
    let mut g = Game::new(Position::from_fen(fen).unwrap());
    for s in moves.split_whitespace() {
        let m = g.pos.parse_move(s).unwrap_or_else(|| panic!("非合法手 {s}"));
        g.play(m);
    }
    g
}
fn can(fen: &str, m: &str) -> bool {
    Position::from_fen(fen).unwrap().parse_move(m).is_some()
}

#[test]
fn castling_conditions() {
    let both = "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1";
    assert!(can(both, "e1g1") && can(both, "e1c1"));
    // チェック中
    assert!(!can("4k3/8/8/8/4r3/8/8/R3K2R w KQ - 0 1", "e1g1"));
    // 通過マス f1 が攻撃されている
    let f_file = "4k3/8/8/8/5r2/8/8/R3K2R w KQ - 0 1";
    assert!(!can(f_file, "e1g1") && can(f_file, "e1c1"));
    // b1 が攻撃されているだけなら、クイーン側へは可能
    assert!(can("4k3/8/8/8/1r6/8/8/R3K2R w KQ - 0 1", "e1c1"));
    // b1 に駒があれば不可
    assert!(!can("4k3/8/8/8/8/8/8/RN2K2R w KQ - 0 1", "e1c1"));
}

#[test]
fn castling_moves_rook_and_rights() {
    assert_eq!(game("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1", "e1c1 e8g8").pos.fen(), "r4rk1/8/8/8/8/8/8/2KR3R w - - 2 2");
    // ルークを取られた側の権利も消える
    assert_eq!(game("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1", "a1a8").pos.fen(), "R3k2r/8/8/8/8/8/8/4K2R b Kk - 0 1");
}

#[test]
fn en_passant() {
    let g = game(START_FEN, "e2e4 a7a6 e4e5 d7d5");
    assert_eq!(g.pos.ep, parse_square("d6").unwrap());
    let g = game(START_FEN, "e2e4 a7a6 e4e5 d7d5 e5d6");
    assert_eq!(g.pos.fen(), "rnbqkbnr/1pp1pppp/p2P4/8/8/8/PPPP1PPP/RNBQKBNR b KQkq - 0 3");
    // 1手待つと権利が消える
    assert!(game(START_FEN, "e2e4 a7a6 e4e5 d7d5 h2h3 h7h6").pos.parse_move("e5d6").is_none());
    // 2つのポーンが同時に横の列から消えてキングが素抜かれる形は不可
    assert!(!can("8/8/8/K2pP2r/8/8/8/4k3 w - d6 0 1", "e5d6"));
}

#[test]
fn promotion() {
    let fen = "1r5k/P7/8/8/8/8/8/K7 w - - 0 1";
    for m in ["a7a8q", "a7a8r", "a7a8b", "a7a8n", "a7b8q", "a7b8n"] {
        assert!(can(fen, m), "{m}");
    }
    assert!(!can(fen, "a7a8"));
    assert_eq!(game(fen, "a7b8n").pos.fen(), "1N5k/8/8/8/8/8/8/K7 b - - 0 1");
}

#[test]
fn threefold_repetition() {
    let g = game(START_FEN, "g1f3 g8f6 f3g1 f6g8 g1f3 g8f6 f3g1");
    assert_eq!(g.outcome(), None);
    let g = game(START_FEN, "g1f3 g8f6 f3g1 f6g8 g1f3 g8f6 f3g1 f6g8");
    assert_eq!(g.outcome(), Some(Outcome::Repetition));
}

#[test]
fn repetition_distinguishes_castling_and_en_passant() {
    // 駒の配置は同じでも、最初の1回はキャスリング権があるので別の局面
    let g = game("4k3/8/8/8/8/8/8/4K2R w K - 0 1", "h1h2 e8e7 h2h1 e7e8 h1h2 e8e7 h2h1 e7e8");
    assert_eq!(g.repetitions(), 2);
    // 最初の1回だけアンパッサンが可能
    let shuffle = "e1e2 e8e7 e2e1 e7e8 e1e2 e8e7 e2e1 e7e8";
    let g = game("4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1", shuffle);
    assert_eq!(g.repetitions(), 2);
    let g = game("4k3/8/8/3pP3/8/8/8/4K3 w - - 0 1", shuffle);
    assert_eq!(g.repetitions(), 3);
}

#[test]
fn fifty_move_rule() {
    assert_eq!(game("4k3/8/8/8/8/8/8/4K2R w - - 98 80", "h1h2").outcome(), None);
    assert_eq!(game("4k3/8/8/8/8/8/8/4K2R w - - 99 80", "h1h2").outcome(), Some(Outcome::FiftyMoves));
    // 100手目がチェックメイトなら、メイトが優先
    assert_eq!(game("6k1/5ppp/8/8/8/8/8/K6R w - - 99 80", "h1h2").outcome(), Some(Outcome::FiftyMoves));
    assert_eq!(game("6k1/5ppp/8/8/8/8/8/K3R3 w - - 99 80", "e1e8").outcome(), Some(Outcome::Checkmate));
}

#[test]
fn insufficient_material_and_mates() {
    let outcome = |fen: &str| Game::new(Position::from_fen(fen).unwrap()).outcome();
    let draw = Some(Outcome::InsufficientMaterial);
    assert_eq!(outcome("4k3/8/8/8/8/8/8/4K3 w - - 0 1"), draw);
    assert_eq!(outcome("4k3/8/8/8/8/8/8/4KN2 w - - 0 1"), draw);
    assert_eq!(outcome("4k3/8/8/8/8/8/8/4KB2 w - - 0 1"), draw);
    assert_eq!(outcome("2b1k3/8/8/8/8/8/8/4KB2 w - - 0 1"), draw); // 同じ色のマス
    assert_eq!(outcome("4kb2/8/8/8/8/8/8/4KB2 w - - 0 1"), None); // 違う色のマス
    assert_eq!(outcome("4k3/8/8/8/8/8/8/4KNN1 w - - 0 1"), None);
    assert_eq!(outcome("4k3/8/8/8/8/8/P7/4K3 w - - 0 1"), None);
    assert_eq!(outcome("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1"), Some(Outcome::Stalemate));
    assert_eq!(outcome("7k/6Q1/6K1/8/8/8/8/8 b - - 0 1"), Some(Outcome::Checkmate));
}

#[test]
fn rejects_bad_fen() {
    for fen in ["", "8/8/8/8/8/8/8/8 w - - 0 1", "4k3/8/8/8/8/8/8/4K3 x - - 0 1", "4k3/9/8/8/8/8/8/4K3 w - - 0 1", "4k3/4R3/8/8/8/8/8/4K3 w - - 0 1", "P3k3/8/8/8/8/8/8/4K3 w - - 0 1"] {
        assert!(Position::from_fen(fen).is_err(), "{fen}");
    }
}
