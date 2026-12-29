//! ブラウザ向けの窓口。文字列を1つの領域でやり取りする。
//!
//! JavaScriptは `buffer()` の位置に命令を書いて `call(長さ)` を呼び、返った長さ分のJSONを読む。
//! 命令は `;` 区切り:
//!   state;<手 手 ...>                      局面の情報（合法手、終局など）
//!   go;<強さ1-5>;<乱数の種>;<ミリ秒>;<手 ...>  AIの手を選ぶ
//!   analyze;<ミリ秒>;<手 ...>               評価値の表示用に全力で読む
//!   reset                                 新しい対局
use crate::{game::*, level, position::*, san::*, search::*};
use std::cell::RefCell;

const BUFFER: usize = 1 << 16;
const HASH_MB: usize = 16;

#[link(wasm_import_module = "env")]
extern "C" {
    /// 探索の途中経過（JSON）を渡す。
    fn on_info(ptr: *const u8, len: usize);
}

thread_local! {
    static IO: RefCell<Vec<u8>> = RefCell::new(vec![0; BUFFER]);
    static SEARCHER: RefCell<Option<Searcher>> = const { RefCell::new(None) };
}

#[no_mangle]
pub extern "C" fn buffer() -> *mut u8 {
    IO.with(|b| b.borrow_mut().as_mut_ptr())
}
#[no_mangle]
pub extern "C" fn buffer_size() -> usize {
    BUFFER
}

#[no_mangle]
pub extern "C" fn call(len: usize) -> usize {
    let input = IO.with(|b| String::from_utf8_lossy(&b.borrow()[..len.min(BUFFER)]).into_owned());
    let out = run(&input).unwrap_or_else(|e| format!("{{\"error\":{e:?}}}"));
    IO.with(|b| {
        let mut b = b.borrow_mut();
        let n = out.len().min(BUFFER);
        b[..n].copy_from_slice(&out.as_bytes()[..n]);
        n
    })
}

fn run(input: &str) -> Result<String, String> {
    let parts: Vec<&str> = input.split(';').collect();
    let number = |i: usize| parts.get(i).and_then(|s| s.trim().parse::<u64>().ok()).ok_or("数値が不正です");
    let limits = |ms| Limits { movetime: Some(ms), ..Default::default() };
    match parts[0] {
        "state" => state(&replay(parts.get(1))?),
        "go" => {
            let (game, _) = replay(parts.get(4))?;
            let (lv, seed, ms) = (number(1)? as u8, number(2)?, number(3)?);
            Ok(with_searcher(|s| {
                let r = level::choose(s, &game, lv, seed, &limits(ms), &mut |i| report(&game, i));
                format!("{{\"best\":\"{}\"}}", r.best)
            }))
        }
        "analyze" => {
            let (game, _) = replay(parts.get(2))?;
            let ms = number(1)?;
            Ok(with_searcher(|s| {
                let r = s.search(&game, &limits(ms), &mut |i| report(&game, i));
                format!("{{\"best\":\"{}\"}}", r.best)
            }))
        }
        "reset" => {
            with_searcher(|s| s.new_game());
            Ok("{}".into())
        }
        _ => Err("不明な命令です".into()),
    }
}

fn with_searcher<T>(f: impl FnOnce(&mut Searcher) -> T) -> T {
    SEARCHER.with(|s| f(s.borrow_mut().get_or_insert_with(|| Searcher::new(HASH_MB))))
}

/// 初期局面から指し進めた対局と、棋譜の表記。
fn replay(moves: Option<&&str>) -> Result<(Game, Vec<String>), String> {
    let mut game = Game::new(Position::start());
    let mut sans = Vec::new();
    for s in moves.unwrap_or(&"").split_whitespace() {
        let m = game.pos.parse_move(s).ok_or_else(|| format!("指せない手です: {s}"))?;
        sans.push(san(&game.pos, m));
        game.play(m);
    }
    Ok((game, sans))
}

fn quoted(items: impl Iterator<Item = String>) -> String {
    items.map(|s| format!("\"{s}\"")).collect::<Vec<_>>().join(",")
}

fn state((game, sans): &(Game, Vec<String>)) -> Result<String, String> {
    let p = &game.pos;
    let outcome = match game.outcome() {
        None => "",
        Some(Outcome::Checkmate) => "checkmate",
        Some(Outcome::Stalemate) => "stalemate",
        Some(Outcome::InsufficientMaterial) => "material",
        Some(Outcome::FiftyMoves) => "fifty",
        Some(Outcome::Repetition) => "repetition",
    };
    Ok(format!(
        "{{\"fen\":\"{}\",\"legal\":[{}],\"san\":[{}],\"check\":{},\"outcome\":\"{outcome}\"}}",
        p.fen(),
        quoted(p.legal_moves().iter().map(Move::to_string)),
        quoted(sans.iter().cloned()),
        p.in_check()
    ))
}

/// 点数は白から見た値に直して渡す。
fn report(game: &Game, i: &Info) {
    let sign = if game.pos.stm == 0 { 1 } else { -1 };
    let mate = mate_in(i.score).map_or("null".into(), |n| (n * sign).to_string());
    let text = format!(
        "{{\"depth\":{},\"cp\":{},\"mate\":{mate},\"nodes\":{},\"ms\":{},\"pv\":[{}]}}",
        i.depth,
        i.score * sign,
        i.nodes,
        i.ms,
        quoted(san_line(&game.pos, i.pv).into_iter())
    );
    unsafe { on_info(text.as_ptr(), text.len()) }
}
