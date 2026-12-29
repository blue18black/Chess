// 駒の絵（自作）。100×100 の枠に、白黒とも同じ形で描く。
const BASE = '<path d="M27 80h46q4 0 4 4v6H23v-6q0-4 4-4z"/>';
const SHAPES = {
  p: `<path d="M36 80c4-10 9-16 9-28h10c0 12 5 18 9 28z"/><circle cx="50" cy="33" r="14"/><rect x="37" y="46" width="26" height="7" rx="3.5"/>${BASE}`,
  r: `<path d="M33 80l4-36h26l4 36z"/><path d="M27 18h11v8h7v-8h10v8h7v-8h11v20l-7 7H34l-7-7z"/>${BASE}<path class="line" d="M36 52h28"/>`,
  n: `<path d="M34 80c-1-16 12-21 14-34-6 5-11 4-15 8-3 4-7 5-10 1-3-3-2-8 2-12 5-6 6-12 13-17l-1-13 11 8c18 1 29 20 27 59z"/>${BASE}<circle class="dot" cx="41" cy="34" r="2.6"/><path class="line" d="M55 27c10 7 13 22 11 44"/>`,
  b: `<path d="M35 80c5-9 8-14 7-25h16c-1 11 2 16 7 25z"/><path d="M50 17c13 10 18 20 14 28-2 5-7 7-14 7s-12-2-14-7c-4-8 1-18 14-28z"/><circle cx="50" cy="14" r="5"/><rect x="35" y="50" width="30" height="7" rx="3.5"/>${BASE}<path class="line" d="M50 28v14M43 35h14"/>`,
  q: `<path d="M31 64l-9-35 15 17 4-26 9 24 9-24 4 26 15-17-9 35z"/><path d="M31 64h38l2 16H29z"/><circle cx="21" cy="27" r="4.5"/><circle cx="41" cy="18" r="4.5"/><circle cx="59" cy="18" r="4.5"/><circle cx="79" cy="27" r="4.5"/>${BASE}<path class="line" d="M33 71h34"/>`,
  k: `<path d="M46 7h8v7h7v8h-7v10h-8V22h-7v-8h7z"/><path d="M50 37c7-12 31-9 29 9-1 10-8 13-10 20H31c-2-7-9-10-10-20-2-18 22-21 29-9z"/><path d="M31 66h38l1 14H30z"/>${BASE}<path class="line" d="M33 73h34M50 40v20"/>`,
};
export const NAMES = { p: 'ポーン', r: 'ルーク', n: 'ナイト', b: 'ビショップ', q: 'クイーン', k: 'キング' };

/** FENの文字（大文字が白）から駒の絵を作る。 */
export function pieceSvg(ch) {
  const white = ch === ch.toUpperCase();
  return `<svg viewBox="0 0 100 100" class="piece ${white ? 'white' : 'black'}" aria-hidden="true">${SHAPES[ch.toLowerCase()]}</svg>`;
}
