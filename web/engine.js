// WASMエンジンの読み込み。画面側（ルールの確認）とWorker側（思考）の両方で使う。
export async function loadEngine(onInfo = () => {}) {
  let wasm;
  const text = (ptr, len) => new TextDecoder().decode(new Uint8Array(wasm.memory.buffer, ptr, len));
  const env = { now_ms: () => performance.now(), on_info: (ptr, len) => onInfo(JSON.parse(text(ptr, len))) };
  const res = await fetch('engine.wasm');
  if (!res.ok) throw new Error(`engine.wasm を読み込めません (${res.status})`);
  wasm = (await WebAssembly.instantiate(await res.arrayBuffer(), { env })).instance.exports;
  return (command) => {
    const bytes = new TextEncoder().encode(command);
    if (bytes.length > wasm.buffer_size()) throw new Error('対局が長すぎます');
    // 呼び出しでメモリが広がると memory.buffer は作り直されるので、位置を先に求めておく
    const at = wasm.buffer();
    new Uint8Array(wasm.memory.buffer, at, bytes.length).set(bytes);
    const len = wasm.call(bytes.length);
    const out = JSON.parse(text(at, len));
    if (out.error) throw new Error(out.error);
    return out;
  };
}
