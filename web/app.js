import { loadEngine } from './engine.js';
import { NAMES, pieceSvg } from './pieces.js';

const LEVELS = [
  { name: '入門', note: 'ときどき何も考えずに指す' },
  { name: '初級', note: '目先の駒の取り合いだけ見る' },
  { name: '中級', note: '浅く読み、たまに緩む' },
  { name: '上級', note: '1手に5万局面を読む' },
  { name: '最強', note: '1手に2秒、全力で読む' },
];
const THINK_MS = 2000; // 「最強」の1手の時間
const ANALYZE_MS = 400; // 評価値を表示するための読み
const MIN_REPLY_MS = 450; // 弱い段階でも、指した手を目で追えるように待つ
const DRAWS = { stalemate: 'ステイルメイト', material: '駒不足', fifty: '50手ルール', repetition: '千日手' };
const SAVE_KEY = 'chess-nnue-1';

const $ = (id) => document.getElementById(id);
const boardEl = $('board');
const squareName = (i) => 'abcdefgh'[i % 8] + (1 + (i >> 3)); // a1=0
const squareIndex = (s) => s.charCodeAt(0) - 97 + (s.charCodeAt(1) - 49) * 8;

let rules; // 画面側のエンジン（合法手と終局の判定）
let game = { moves: [], human: 'w', level: 3 };
let next = { human: 'w', level: 3 }; // 次の対局の設定
let show = { bar: true, line: false, solid: true };
let view = null; // 3Dの盤（使えないときは null のまま、平面の盤で遊ぶ）
let flipped = false;
let state; // rules('state;...') の結果
let pieces = []; // マス番号 → FENの文字
let selected = null;
let promoting = null;
let evaluation = null; // 表示している読み {info, ply}
let reading = null; // 計算中の最新の読み {info, ply, cp}
let shownAt = 0;

/* ---------- AI（Worker） ---------- */
let worker = null;
let jobId = 0;
let pending = null; // {id, kind, ply, began}

function stopWorker() {
  // 計算中は合図を受け取れないので、Workerごと止めて作り直す
  if (pending) { worker?.terminate(); worker = null; pending = null; }
}
function ask(kind, command) {
  if (!worker) {
    worker = new Worker('worker.js', { type: 'module' });
    worker.onmessage = ({ data }) => onWorker(data);
    worker.onerror = (e) => { e.preventDefault?.(); fail('AIを読み込めませんでした'); };
  }
  reading = null;
  pending = { id: ++jobId, kind, ply: game.moves.length, began: performance.now() };
  worker.postMessage({ id: pending.id, command });
}
function fail(message) {
  stopWorker();
  worker?.terminate(); worker = null;
  $('status').textContent = `${message}。ページを読み込み直してください。`;
}
async function onWorker(data) {
  if (!pending || data.id !== pending.id) return;
  if (data.type === 'error') return fail(data.message);
  const job = pending;
  if (data.type === 'info') {
    // 弱い段階のAI自身の読みは浅すぎるので、表示には使わない
    if (job.kind === 'analyze' || game.level === 5) read(data.info, job);
    return;
  }
  showReading(); // 読み終わった値を出す
  if (job.kind === 'analyze') { pending = null; proceed(); return; }
  const rest = MIN_REPLY_MS - (performance.now() - job.began);
  if (rest > 0) await new Promise((r) => setTimeout(r, rest));
  if (pending !== job) return; // 待っている間に「待った」や新しい対局が押された
  pending = null;
  play(data.result.best);
}

/* 読みが1手深くなるたびに点数は小刻みに上下する。そのまま出すとメーターがかくつくので、
   続く2回の平均を取り、読み終わったとき（「最強」が長く考えている間は0.7秒おき）だけ画面に出す */
const LIVE_MS = 700;
const LIVE_DEPTH = 6;
function read(info, job) {
  const before = reading?.ply === job.ply ? reading.info : null;
  const steady = before && before.mate == null && info.mate == null;
  reading = { info, ply: job.ply, cp: steady ? (before.cp + info.cp) / 2 : info.cp };
  if (job.kind === 'go' && info.depth >= LIVE_DEPTH && performance.now() - Math.max(shownAt, job.began) > LIVE_MS) showReading();
}
function showReading() {
  if (!reading) return;
  evaluation = { ...evaluation, info: { ...reading.info, cp: reading.cp }, ply: reading.ply };
  shownAt = performance.now();
  renderEvaluation();
}

/* ---------- 対局の進行 ---------- */
const turn = () => (game.moves.length % 2 ? 'b' : 'w');
const humanTurn = () => !state.outcome && turn() === game.human;
const thinking = () => !state.outcome && !humanTurn();

function refresh() {
  state = rules(`state;${game.moves.join(' ')}`);
  pieces = Array(64).fill('');
  state.fen.split(' ')[0].split('/').forEach((row, r) => {
    let f = 0;
    for (const c of row) if (c > '0' && c < '9') f += +c; else pieces[(7 - r) * 8 + f++] = c;
  });
}
function proceed() {
  if (pending) return;
  if (thinking()) {
    const seed = crypto.getRandomValues(new Uint32Array(1))[0];
    ask('go', `go;${game.level};${seed};${THINK_MS};${game.moves.join(' ')}`);
  } else if (!state.outcome && (show.bar || show.line) && evaluation?.analyzed !== game.moves.length) {
    evaluation = { ...evaluation, analyzed: game.moves.length };
    const ply = game.moves.length;
    ask('analyze', `analyze;${ANALYZE_MS};${game.moves.join(' ')}`);
    pending.ply = ply;
  }
  renderStatus();
}
function play(uci, dragged = false) {
  if (!state.legal.includes(uci)) return;
  // プレイヤーが指したら、表示用の読みは途中でやめてAIの番に移る
  if (pending?.kind === 'analyze') stopWorker();
  game.moves.push(uci);
  selected = null;
  refresh();
  save();
  render();
  if (!dragged && !solid()) slide(uci);
  proceed();
}
function undoTarget() {
  // 自分が最後に指した手の直前まで戻す
  for (let n = game.moves.length - 1; n >= 0; n--) if ((n % 2 ? 'b' : 'w') === game.human) return n;
  return -1;
}
function undo() {
  const n = undoTarget();
  if (n < 0) return;
  stopWorker();
  closePromotion();
  game.moves.length = n;
  selected = null;
  evaluation = null;
  refresh();
  save();
  render();
  proceed();
}
function start() {
  stopWorker();
  closePromotion();
  game = { moves: [], ...next };
  flipped = game.human === 'b';
  selected = null;
  evaluation = null;
  refresh();
  save();
  render();
  proceed();
}

/* ---------- 保存 ---------- */
function save() {
  try { localStorage.setItem(SAVE_KEY, JSON.stringify({ game, next, show, flipped })); } catch { /* 保存できなくても遊べる */ }
}
function restore() {
  try {
    const s = JSON.parse(localStorage.getItem(SAVE_KEY));
    if (!s) return;
    const setting = (o) => ({ human: o.human === 'b' ? 'b' : 'w', level: Math.min(5, Math.max(1, o.level | 0)) });
    rules(`state;${s.game.moves.join(' ')}`); // 壊れた記録ならここで例外になる
    game = { moves: s.game.moves, ...setting(s.game) };
    next = setting(s.next);
    show = { bar: !!s.show.bar, line: !!s.show.line, solid: s.show.solid !== false };
    flipped = !!s.flipped;
  } catch { /* 読めない記録は使わない */ }
}

/* ---------- 盤 ---------- */
const order = () => Array.from({ length: 64 }, (_, i) => (flipped ? (i >> 3) * 8 + 7 - (i % 8) : (7 - (i >> 3)) * 8 + (i % 8)));

function buildBoard() {
  for (let i = 0; i < 64; i++) {
    const b = document.createElement('button');
    b.type = 'button';
    boardEl.append(b);
  }
}
function render() {
  const last = game.moves.at(-1);
  const marks = last ? [squareIndex(last), squareIndex(last.slice(2))] : [];
  const targets = new Set(selected === null ? [] : state.legal.filter((m) => m.startsWith(squareName(selected))).map((m) => squareIndex(m.slice(2))));
  const king = state.check ? pieces.indexOf(turn() === 'w' ? 'K' : 'k') : -1;
  order().forEach((sq, i) => {
    const el = boardEl.children[i];
    const pc = pieces[sq];
    el.dataset.sq = sq;
    el.className = [
      'sq', (sq + (sq >> 3)) % 2 ? 'light' : 'dark',
      marks.includes(sq) && 'last', sq === selected && 'selected', sq === king && 'check',
      targets.has(sq) && (pc ? 'target take' : 'target'),
      pc && humanTurn() && isMine(pc) && 'mine',
    ].filter(Boolean).join(' ');
    el.innerHTML = (i % 8 === 0 ? `<i class="rank">${1 + (sq >> 3)}</i>` : '') + (i > 55 ? `<i class="file">${'abcdefgh'[sq % 8]}</i>` : '') + (pc ? pieceSvg(pc) : '');
    el.setAttribute('aria-label', squareName(sq) + (pc ? ` ${pc < 'a' ? '白' : '黒'}の${NAMES[pc.toLowerCase()]}` : '') + (targets.has(sq) ? ' ここに指せる' : ''));
  });
  view?.sync({ pieces, last: marks.length ? marks : [-1, -1], targets, selected: selected ?? -1, check: king, flipped });
  renderPlayers();
  renderMoves();
  renderStatus();
  renderEvaluation();
  $('undo').disabled = undoTarget() < 0;
  $('copy').disabled = !game.moves.length;
}
const solid = () => !!view && show.solid;
const isMine = (pc) => (pc < 'a' ? 'w' : 'b') === game.human;

function slide(uci) {
  if (matchMedia('(prefers-reduced-motion:reduce)').matches) return;
  const move = (from, to) => {
    const at = (s) => boardEl.querySelector(`[data-sq="${squareIndex(s)}"]`);
    const el = at(to), a = at(from).getBoundingClientRect(), b = el.getBoundingClientRect(), svg = el.querySelector('svg');
    if (!svg) return;
    el.style.zIndex = 2; // 動いている間、ほかのマスの下に隠れないようにする
    svg.animate([{ transform: `translate(${a.x - b.x}px,${a.y - b.y}px)` }, { transform: 'none' }], { duration: 170, easing: 'ease-out' })
      .finished.catch(() => {}).then(() => { el.style.zIndex = ''; });
  };
  move(uci.slice(0, 2), uci.slice(2, 4));
  if (state.san.at(-1).startsWith('O-O')) {
    const r = uci[1];
    if (uci[2] === 'g') move(`h${r}`, `f${r}`); else move(`a${r}`, `d${r}`);
  }
}

/* ---------- 操作（押して選ぶ・引っぱって動かす・キーボード） ---------- */
function tryMove(from, to, dragged) {
  const base = squareName(from) + squareName(to);
  const options = state.legal.filter((m) => m.startsWith(base));
  if (!options.length) return false;
  if (options.length > 1) askPromotion(base, dragged); else play(options[0], dragged);
  return true;
}
function press(sq) {
  if (!humanTurn() || promoting) return;
  if (selected !== null && selected !== sq && tryMove(selected, sq)) return;
  selected = selected !== sq && pieces[sq] && isMine(pieces[sq]) ? sq : null;
  render();
}
let drag = null;
let swallowClick = false;
boardEl.addEventListener('pointerdown', (e) => {
  swallowClick = false;
  const el = e.target.closest('.sq');
  if (!el || e.button || !humanTurn() || promoting) return;
  const sq = +el.dataset.sq;
  if (pieces[sq] && isMine(pieces[sq])) drag = { sq, x: e.clientX, y: e.clientY, id: e.pointerId, ghost: null };
});
addEventListener('pointermove', (e) => {
  if (!drag || e.pointerId !== drag.id) return;
  if (!drag.ghost) {
    if (Math.hypot(e.clientX - drag.x, e.clientY - drag.y) < 7) return;
    selected = drag.sq;
    render();
    const el = boardEl.querySelector(`[data-sq="${drag.sq}"]`), size = el.getBoundingClientRect().width;
    drag.ghost = document.createElement('div');
    drag.ghost.className = 'ghost';
    drag.ghost.style.width = drag.ghost.style.height = `${size}px`;
    drag.ghost.innerHTML = pieceSvg(pieces[drag.sq]);
    document.body.append(drag.ghost);
    el.classList.add('lifted');
  }
  const over = squareAt(e);
  for (const el of boardEl.children) el.classList.toggle('over', +el.dataset.sq === over && el.classList.contains('target'));
  drag.ghost.style.transform = `translate(${e.clientX}px,${e.clientY}px) translate(-50%,-50%)`;
});
const squareAt = (e) => { const el = document.elementFromPoint(e.clientX, e.clientY)?.closest?.('.sq'); return el ? +el.dataset.sq : -1; };
function endDrag(e, cancelled) {
  if (!drag || e.pointerId !== drag.id) return;
  const { sq, ghost } = drag;
  drag = null;
  if (!ghost) return; // 動かしていなければ、続く click で処理する
  ghost.remove();
  swallowClick = true;
  const to = cancelled ? -1 : squareAt(e);
  if (to < 0 || to === sq || !humanTurn() || !tryMove(sq, to, true)) { selected = null; render(); }
}
addEventListener('pointerup', (e) => endDrag(e, false));
addEventListener('pointercancel', (e) => endDrag(e, true));
boardEl.addEventListener('click', (e) => {
  if (swallowClick) { swallowClick = false; return; }
  const el = e.target.closest('.sq');
  if (el) press(+el.dataset.sq);
});
boardEl.addEventListener('keydown', (e) => {
  const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -8, ArrowDown: 8 }[e.key];
  if (!step) return;
  const list = [...boardEl.children], i = list.indexOf(document.activeElement);
  if (i < 0) return;
  e.preventDefault();
  const n = i + step;
  if (n >= 0 && n < 64 && (Math.abs(step) === 8 || n >> 3 === i >> 3)) list[n].focus();
});

function askPromotion(base, dragged) {
  promoting = { base, dragged };
  const box = $('promotion');
  box.querySelector('.choices').innerHTML = ['q', 'r', 'b', 'n']
    .map((k) => `<button type="button" data-kind="${k}" aria-label="${NAMES[k]}">${pieceSvg(game.human === 'w' ? k.toUpperCase() : k)}<span>${NAMES[k]}</span></button>`).join('');
  box.hidden = false;
  box.querySelector('button').focus();
}
function closePromotion() { promoting = null; $('promotion').hidden = true; }
$('promotion').addEventListener('click', (e) => {
  const kind = e.target.closest('[data-kind]')?.dataset.kind;
  if (kind) { const { base, dragged } = promoting; closePromotion(); play(base + kind, dragged); }
  else if (e.target === e.currentTarget || e.target.closest('.cancel')) { closePromotion(); selected = null; render(); }
});
addEventListener('keydown', (e) => { if (e.key === 'Escape' && promoting) { closePromotion(); selected = null; render(); } });

/* ---------- 盤のまわりの表示 ---------- */
function renderPlayers() {
  const count = {};
  for (const p of pieces) if (p) count[p] = (count[p] ?? 0) + 1;
  const full = { p: 8, n: 2, b: 2, r: 2, q: 1 };
  const value = { p: 1, n: 3, b: 3, r: 5, q: 9 };
  const total = (white) => Object.keys(value).reduce((s, k) => s + value[k] * (count[white ? k.toUpperCase() : k] ?? 0), 0);
  const draw = (el, color) => {
    const enemy = (k) => (color === 'w' ? k : k.toUpperCase());
    const taken = ['q', 'r', 'b', 'n', 'p'].flatMap((k) => Array(Math.max(0, full[k] - (count[enemy(k)] ?? 0))).fill(enemy(k)));
    const lead = total(color === 'w') - total(color !== 'w');
    const ai = color !== game.human;
    el.classList.toggle('active', !state.outcome && turn() === color);
    el.innerHTML = `<span class="chip ${color === 'w' ? 'w' : 'b'}"></span><b>${ai ? `AI ${game.level}・${LEVELS[game.level - 1].name}` : 'あなた'}</b><span class="taken">${taken.map(pieceSvg).join('')}${lead > 0 ? `<em>+${lead}</em>` : ''}</span>`;
  };
  draw($('top'), flipped ? 'w' : 'b');
  draw($('bottom'), flipped ? 'b' : 'w');
}
function result() {
  return state.outcome === 'checkmate' ? (turn() === 'w' ? '0-1' : '1-0') : state.outcome ? '1/2-1/2' : '*';
}
function renderStatus() {
  const s = $('status');
  s.classList.toggle('over', !!state.outcome);
  if (state.outcome === 'checkmate') s.textContent = turn() === game.human ? 'チェックメイト。AIの勝ちです' : 'チェックメイト。あなたの勝ちです！';
  else if (state.outcome) s.textContent = `引き分け（${DRAWS[state.outcome]}）`;
  else if (thinking()) s.textContent = 'AIが考えています…';
  else s.textContent = state.check ? 'チェックされています。あなたの番です' : 'あなたの番です';
}
function renderEvaluation() {
  $('eval').hidden = !show.bar;
  $('line').hidden = !show.line;
  const info = evaluation?.info;
  let cp = info?.cp ?? 0;
  let label = '–';
  if (state.outcome) {
    cp = { '1-0': 1e5, '0-1': -1e5 }[result()] ?? 0;
    label = result() === '1/2-1/2' ? '½' : result();
  } else if (info?.mate != null) {
    cp = info.mate > 0 ? 1e5 : -1e5;
    label = `${info.mate > 0 ? '白' : '黒'} 詰み${Math.abs(info.mate)}`;
  } else if (info) label = (cp > 0 ? '+' : cp < 0 ? '−' : '') + (Math.abs(cp) / 100).toFixed(1);
  const white = 1 / (1 + 10 ** (-cp / 400));
  $('eval').classList.toggle('flipped', flipped);
  $('fill').style.transform = `scaleX(${white.toFixed(4)})`;
  $('score').textContent = label;
  $('eval').setAttribute('aria-label', `評価値（白から見た値） ${label}`);
  let text = '読み筋を計算しています…';
  if (state.outcome) text = '対局は終わりました';
  else if (info?.pv.length) {
    let n = evaluation.ply;
    text = `深さ${info.depth}　` + info.pv.slice(0, 10).map((m, i) => { const k = n + i; return (k % 2 === 0 ? `${k / 2 + 1}.` : i === 0 ? `${(k + 1) / 2}…` : '') + m; }).join(' ');
  }
  $('line').textContent = text;
}
function renderMoves() {
  const el = $('moves');
  let html = '';
  for (let i = 0; i < state.san.length; i += 2)
    html += `<li><span>${state.san[i]}</span><span>${state.san[i + 1] ?? ''}</span></li>`;
  el.innerHTML = html;
  $('empty').hidden = !!html;
  el.scrollTop = el.scrollHeight;
}

/* ---------- 棋譜 ---------- */
function pgn() {
  const d = new Date(), pad = (n) => String(n).padStart(2, '0');
  const ai = `Chess AI (Level ${game.level})`;
  const tags = { Event: 'Casual game', Site: location.origin + location.pathname, Date: `${d.getFullYear()}.${pad(d.getMonth() + 1)}.${pad(d.getDate())}`, Round: '-', White: game.human === 'w' ? 'Player' : ai, Black: game.human === 'w' ? ai : 'Player', Result: result() };
  const words = state.san.flatMap((m, i) => (i % 2 ? [m] : [`${i / 2 + 1}.`, m]));
  words.push(result());
  const lines = [''];
  for (const w of words) { if (lines.at(-1).length + w.length > 78) lines.push(''); lines[lines.length - 1] += (lines.at(-1) ? ' ' : '') + w; }
  return `${Object.entries(tags).map(([k, v]) => `[${k} "${v}"]`).join('\n')}\n\n${lines.join('\n')}\n`;
}
async function copyPgn() {
  const text = pgn();
  let ok = true;
  try { await navigator.clipboard.writeText(text); } catch {
    const t = document.createElement('textarea');
    t.value = text; t.style.cssText = 'position:fixed;opacity:0';
    document.body.append(t); t.select();
    ok = document.execCommand('copy'); t.remove();
  }
  const b = $('copy');
  b.textContent = ok ? 'コピーしました' : 'コピーできません';
  setTimeout(() => { b.textContent = '棋譜をコピー'; }, 1600);
}

/* ---------- 設定 ---------- */
function renderSettings() {
  for (const b of document.querySelectorAll('[data-side]')) b.setAttribute('aria-pressed', String(b.dataset.side === next.human));
  for (const b of document.querySelectorAll('[data-level]')) b.setAttribute('aria-pressed', String(+b.dataset.level === next.level));
  $('note').textContent = `${LEVELS[next.level - 1].name}：${LEVELS[next.level - 1].note}`;
  $('show-bar').checked = show.bar;
  $('show-line').checked = show.line;
  $('show-solid').checked = show.solid;
  document.body.classList.toggle('g3d', solid());
}
$('levels').innerHTML = LEVELS.map((l, i) => `<button type="button" data-level="${i + 1}" aria-label="強さ${i + 1} ${l.name}">${i + 1}</button>`).join('');
document.querySelector('.setup').addEventListener('click', (e) => {
  const b = e.target.closest('button');
  if (b?.dataset.side) next.human = b.dataset.side;
  else if (b?.dataset.level) next.level = +b.dataset.level;
  else return;
  renderSettings();
  save();
});
$('start').addEventListener('click', start);
$('undo').addEventListener('click', undo);
$('flip').addEventListener('click', () => { flipped = !flipped; save(); render(); });
$('angle').addEventListener('click', () => view?.reset());
$('copy').addEventListener('click', copyPgn);
for (const [id, key] of [['show-bar', 'bar'], ['show-line', 'line']])
  $(id).addEventListener('change', (e) => { show[key] = e.target.checked; save(); renderEvaluation(); proceed(); });

$('show-solid').addEventListener('change', (e) => { show.solid = e.target.checked; save(); renderSettings(); });

/* ---------- 3Dの盤 ---------- */
async function build3d() {
  try {
    const { create } = await import('./view3d.js');
    view = create($('frame'), {
      pick: press,
      canGrab: (sq) => humanTurn() && !promoting && !!pieces[sq] && isMine(pieces[sq]),
      lift: (sq) => { selected = sq; render(); },
      drop: (from, to) => { if (to < 0 || to === from || !humanTurn() || !tryMove(from, to, true)) { selected = null; render(); } },
      turned: (moved) => { $('angle').disabled = !moved; },
      lost: () => { view = null; $('solid-toggle').hidden = true; renderSettings(); },
    });
    $('solid-toggle').hidden = false;
    render();
    renderSettings();
  } catch (e) { console.warn('3Dの盤は使えません', e); }
}

/* ---------- 開始 ---------- */
buildBoard();
try {
  rules = await loadEngine();
  restore();
  refresh();
  renderSettings();
  render();
  document.body.classList.add('ready');
  build3d();
  proceed();
} catch (e) {
  console.error(e);
  $('status').textContent = '読み込めませんでした。ページを開き直してください。';
}
