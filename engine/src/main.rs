mod uci;

use chess_engine::{eval, game::Game, movegen::perft, nnue::Network, position::*, san::san, search::*};
use std::io::{self, BufRead, Write};
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        None => {
            uci::run();
            Ok(())
        }
        Some("bench") => bench(&args[1..]),
        Some("perft") => run_perft(&args[1..]),
        Some("replay") => replay(),
        Some("evals") => evals(&args[1..]),
        Some("quiet") => quiet(),
        _ => Err("使い方:\n  chess-engine                    (UCIモード)\n  chess-engine bench [深さ]\n  chess-engine perft <深さ> [FEN]\n  chess-engine replay  (標準入力: FEN;手 手 ...)\n  chess-engine evals [重み]       (標準入力: FEN)\n  chess-engine quiet              (標準入力: FEN)".into()),
    };
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn run_perft(args: &[String]) -> Result<(), String> {
    let depth: u32 = args.first().and_then(|s| s.parse().ok()).ok_or("深さを指定してください")?;
    let fen = if args.len() > 1 { args[1..].join(" ") } else { START_FEN.into() };
    let pos = Position::from_fen(&fen)?;
    let start = Instant::now();
    let mut total = 0;
    if depth == 0 {
        total = 1;
    } else {
        for &m in pos.legal_moves().iter() {
            let n = perft(&pos.make_move(m), depth - 1);
            println!("{m}: {n}");
            total += n;
        }
    }
    let secs = start.elapsed().as_secs_f64();
    println!("合計 {total}  {secs:.3}秒  {:.1}M/秒", total as f64 / secs / 1e6);
    Ok(())
}

/// 決まった局面を決まった深さまで読む。探索を変えていなければ局面数は毎回同じになる。
fn bench(args: &[String]) -> Result<(), String> {
    const FENS: [&str; 6] = [
        START_FEN,
        "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
        "r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10",
        "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
        "2r3k1/pp3ppp/4pn2/3p4/3P4/2N1P3/PP3PPP/2R3K1 w - - 0 20",
        "8/5k2/3p4/1p1Pp2p/pP2Pp1P/P4P1K/8/8 b - - 0 1",
    ];
    let depth = args.first().and_then(|s| s.parse().ok()).unwrap_or(7);
    let limits = Limits { depth: Some(depth), ..Default::default() };
    let start = Instant::now();
    let mut nodes = 0;
    for fen in FENS {
        let mut s = Searcher::new(16);
        let r = s.search(&Game::new(Position::from_fen(fen)?), &limits, &mut |_| {});
        println!("{:>10} {:>6} {:<6} {fen}", r.nodes, r.score, r.best.to_string());
        nodes += r.nodes;
    }
    let secs = start.elapsed().as_secs_f64();
    println!("合計 {nodes} 局面  {secs:.2}秒  {:.2}M局面/秒", nodes as f64 / secs / 1e6);
    Ok(())
}

/// 他の実装との照合用。各局面について
/// `FEN|合法手(辞書順)|チェック|駒不足|50手|3回目の同一局面|終局|棋譜表記(合法手と同じ順)` を出力する。
fn replay() -> Result<(), String> {
    let mut out = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        let (fen, moves) = line.split_once(';').ok_or("形式は FEN;手 手 ... です")?;
        let mut game = Game::new(Position::from_fen(fen)?);
        let mut todo = moves.split_whitespace();
        loop {
            let p = &game.pos;
            if p.hash != p.compute_hash() {
                return Err(format!("ハッシュの差分更新が不一致: {}", p.fen()));
            }
            let mut legal: Vec<String> = p.legal_moves().iter().map(Move::to_string).collect();
            legal.sort();
            let sans: Vec<String> = legal.iter().map(|s| san(p, p.parse_move(s).unwrap())).collect();
            writeln!(
                out,
                "{}|{}|{}|{}|{}|{}|{}|{}",
                p.fen(),
                legal.join(" "),
                p.in_check() as u8,
                p.insufficient_material() as u8,
                (p.halfmove >= 100 && !legal.is_empty()) as u8,
                (game.repetitions() >= 3) as u8,
                game.outcome().is_some() as u8,
                sans.join(" ")
            )
            .map_err(|e| e.to_string())?;
            let Some(s) = todo.next() else { break };
            let m = p.parse_move(s).ok_or_else(|| format!("非合法手 {s}: {}", p.fen()))?;
            game.play(m);
        }
    }
    Ok(())
}

/// 学習側との照合用。各FENの評価値（探索なし、手番側から）を1行ずつ出す。重みを渡すとNNUE、なければ手作りの評価。
fn evals(args: &[String]) -> Result<(), String> {
    let net = match args.first() {
        Some(path) => Some(Network::from_bytes(&std::fs::read(path).map_err(|e| format!("{path}: {e}"))?)?),
        None => None,
    };
    let mut out = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let p = Position::from_fen(&line.map_err(|e| e.to_string())?)?;
        let score = net.as_ref().map_or_else(|| eval::evaluate(&p), |n| n.evaluate(&p));
        writeln!(out, "{score}").map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// 学習データ選び用。各FENについて、手作りの評価での「そのままの点数」と「駒の取り合いを読んだ点数」を出す。
fn quiet() -> Result<(), String> {
    let mut s = Searcher::new(1);
    s.set_network(None);
    let mut out = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let p = Position::from_fen(&line.map_err(|e| e.to_string())?)?;
        writeln!(out, "{} {}", eval::evaluate(&p), s.quiet_score(&p)).map_err(|e| e.to_string())?;
    }
    Ok(())
}
