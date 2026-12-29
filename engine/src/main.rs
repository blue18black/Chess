use chess_engine::{game::Game, movegen::perft, position::*};
use std::io::{self, BufRead, Write};
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("perft") => run_perft(&args[1..]),
        Some("replay") => replay(),
        _ => Err("使い方:\n  chess-engine perft <深さ> [FEN]\n  chess-engine replay  (標準入力: FEN;手 手 ...)".into()),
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

/// 他の実装との照合用。各局面について
/// `FEN|合法手(辞書順)|チェック|駒不足|50手|3回目の同一局面|終局` を出力する。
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
            writeln!(
                out,
                "{}|{}|{}|{}|{}|{}|{}",
                p.fen(),
                legal.join(" "),
                p.in_check() as u8,
                p.insufficient_material() as u8,
                (p.halfmove >= 100 && !legal.is_empty()) as u8,
                (game.repetitions() >= 3) as u8,
                game.outcome().is_some() as u8
            )
            .map_err(|e| e.to_string())?;
            let Some(s) = todo.next() else { break };
            let m = p.parse_move(s).ok_or_else(|| format!("非合法手 {s}: {}", p.fen()))?;
            game.play(m);
        }
    }
    Ok(())
}
