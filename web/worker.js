// AIの思考。画面と別に動くので、考えている間も操作が止まらない。
import { loadEngine } from './engine.js';

let job = 0;
const ready = loadEngine((info) => postMessage({ type: 'info', id: job, info }));

onmessage = async ({ data }) => {
  try {
    const call = await ready;
    job = data.id;
    postMessage({ type: 'done', id: data.id, result: call(data.command) });
  } catch (e) {
    postMessage({ type: 'error', id: data.id, message: String(e?.message ?? e) });
  }
};
