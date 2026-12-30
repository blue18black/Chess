//! UCIプロトコル。探索は別スレッドで動かし、途中でも stop や isready に答える。
use chess_engine::{game::Game, level, nnue::Network, position::*, search::*, tt::Table};
use std::io::{self, BufRead, Write};
use std::sync::{atomic::Ordering, Arc};
use std::thread::JoinHandle;

const DEFAULT_HASH: usize = 16;
const DEFAULT_OVERHEAD: u64 = 10;

fn say(s: &str) {
    let mut out = io::stdout().lock();
    // 相手側が閉じていたら、次の入力待ちで終了する
    let _ = writeln!(out, "{s}");
    let _ = out.flush();
}

struct Uci {
    game: Game,
    overhead: u64,
    /// 対戦ページの強さ（1〜5）。0なら使わない
    level: u8,
    seed: u64,
    stop: Arc<std::sync::atomic::AtomicBool>,
    idle: Option<Searcher>,
    running: Option<JoinHandle<Searcher>>,
}

impl Uci {
    /// 探索が終わるのを待って、探索部を取り戻す。
    fn searcher(&mut self) -> &mut Searcher {
        if let Some(h) = self.running.take() {
            self.idle = Some(h.join().expect("探索スレッドが異常終了しました"));
        }
        self.idle.as_mut().expect("探索部は待機中か実行中のどちらか")
    }
    fn halt(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.searcher();
    }

    fn position(&mut self, args: &str) -> Result<(), String> {
        let (head, moves) = match args.split_once("moves") {
            Some((h, m)) => (h.trim(), m),
            None => (args.trim(), ""),
        };
        let fen = if head == "startpos" {
            START_FEN
        } else {
            head.strip_prefix("fen ").ok_or("positionの形式が不正です")?
        };
        let mut game = Game::new(Position::from_fen(fen)?);
        for s in moves.split_whitespace() {
            game.play(game.pos.parse_move(s).ok_or_else(|| format!("非合法手: {s}"))?);
        }
        self.game = game;
        Ok(())
    }

    fn go(&mut self, args: &str) {
        self.halt();
        let mut l = Limits { overhead: self.overhead, ..Default::default() };
        let mut it = args.split_whitespace();
        let white = self.game.pos.stm == 0;
        while let Some(key) = it.next() {
            if matches!(key, "infinite" | "ponder") {
                continue;
            }
            // 時間切れ後は負の残り時間が来ることがある
            let Some(v) = it.next().and_then(|s| s.parse::<i64>().ok()) else { continue };
            let v = v.max(0) as u64;
            match key {
                "depth" => l.depth = Some(v.min(MAX_PLY as u64) as i32),
                "nodes" => l.nodes = Some(v),
                "movetime" => l.movetime = Some(v),
                "wtime" if white => l.time = Some(v),
                "btime" if !white => l.time = Some(v),
                "winc" if white => l.inc = v,
                "binc" if !white => l.inc = v,
                "movestogo" => l.moves_to_go = Some(v),
                _ => {}
            }
        }
        let infinite = args.split_whitespace().any(|w| w == "infinite");
        self.stop.store(false, Ordering::Relaxed);
        let stop = self.stop.clone();
        let game = self.game.clone();
        let (level, seed) = (self.level, self.seed);
        let mut s = self.idle.take().expect("halt の後なので待機中");
        self.running = Some(
            std::thread::Builder::new()
                .stack_size(16 << 20)
                .spawn(move || {
                    let mut info = |i: &Info| say(&format_info(i));
                    let r = if level == 0 {
                        s.search(&game, &l, &mut info)
                    } else {
                        level::choose(&mut s, &game, level, seed, &l, &mut info)
                    };
                    // infinite では stop が来るまで bestmove を返してはいけない
                    while infinite && !stop.load(Ordering::Relaxed) {
                        std::thread::sleep(std::time::Duration::from_millis(1));
                    }
                    say(&format!("bestmove {}", r.best));
                    s
                })
                .expect("探索スレッドを作れません"),
        );
    }

    fn set_option(&mut self, args: &str) -> Result<(), String> {
        let rest = args.trim().strip_prefix("name ").ok_or("setoptionの形式が不正です")?;
        let (name, value) = rest.split_once(" value ").unwrap_or((rest, ""));
        let number = || value.trim().parse::<usize>().map_err(|_| format!("値が不正です: {value}"));
        match name.trim().to_ascii_lowercase().as_str() {
            "hash" => {
                let mb = number()?.clamp(1, 4096);
                self.halt();
                self.searcher().tt = Table::new(mb);
            }
            "move overhead" => self.overhead = number()?.min(5000) as u64,
            "level" => self.level = number()?.min(5) as u8,
            "seed" => self.seed = number()? as u64,
            "threads" => {}
            // 比較用。重みファイルか、built-in（組み込みの重み）か、none（手作りの評価）
            "evalfile" => {
                let net = match value.trim() {
                    "" | "built-in" => Some(Network::builtin()),
                    "none" => None,
                    path => {
                        let data = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
                        Some(Arc::new(Network::from_bytes(&data)?))
                    }
                };
                self.halt();
                self.searcher().set_network(net);
            }
            other => return Err(format!("不明なオプション: {other}")),
        }
        Ok(())
    }
}

fn format_info(i: &Info) -> String {
    let score = match mate_in(i.score) {
        Some(n) => format!("mate {n}"),
        None => format!("cp {}", i.score),
    };
    let pv: Vec<String> = i.pv.iter().map(Move::to_string).collect();
    format!(
        "info depth {} seldepth {} score {score} nodes {} nps {} hashfull {} time {} pv {}",
        i.depth,
        i.seldepth,
        i.nodes,
        i.nodes * 1000 / i.ms.max(1),
        i.hashfull,
        i.ms,
        pv.join(" ")
    )
}

pub fn run() {
    let searcher = Searcher::new(DEFAULT_HASH);
    let mut u = Uci {
        game: Game::new(Position::start()),
        overhead: DEFAULT_OVERHEAD,
        level: 0,
        seed: 0,
        stop: searcher.stop.clone(),
        idle: Some(searcher),
        running: None,
    };
    let mut infinite = false;
    for line in io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let line = line.trim();
        let (cmd, args) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let result = match cmd {
            "uci" => {
                say(&format!("id name Chess NNUE {}", env!("CARGO_PKG_VERSION")));
                say("id author blue18black");
                say(&format!("option name Hash type spin default {DEFAULT_HASH} min 1 max 4096"));
                say("option name Threads type spin default 1 min 1 max 1");
                say(&format!("option name Move Overhead type spin default {DEFAULT_OVERHEAD} min 0 max 5000"));
                say("option name EvalFile type string default built-in");
                say("option name Level type spin default 0 min 0 max 5");
                say("option name Seed type spin default 0 min 0 max 2147483647");
                say("uciok");
                Ok(())
            }
            "isready" => {
                say("readyok");
                Ok(())
            }
            "ucinewgame" => {
                u.halt();
                u.searcher().new_game();
                Ok(())
            }
            "position" => u.position(args),
            "go" => {
                infinite = args.contains("infinite");
                u.go(args);
                Ok(())
            }
            "setoption" => u.set_option(args),
            "stop" => {
                u.halt();
                Ok(())
            }
            "quit" => {
                u.halt();
                return;
            }
            "d" => {
                say(&u.game.pos.fen());
                Ok(())
            }
            _ => Ok(()),
        };
        if let Err(e) = result {
            say(&format!("info string {e}"));
        }
    }
    // 入力が閉じたら、制限つきの探索は最後まで待って終わる
    if infinite {
        u.halt();
    } else {
        u.searcher();
    }
}
