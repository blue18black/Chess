// 3D の盤。表示と、どこを押したか・どこへ引っぱったかを伝えることだけを受け持つ（ルールと AI は知らない）。
import * as THREE from 'three';
import { RoomEnvironment } from 'three/addons/environments/RoomEnvironment.js';
import { RoundedBoxGeometry } from 'three/addons/geometries/RoundedBoxGeometry.js';
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js';

const PI = Math.PI;
const V3 = (x, y, z) => new THREE.Vector3(x, y, z);
const clamp = (v, a, b) => Math.min(b, Math.max(a, v));
const damp = (dt, k) => 1 - Math.exp(-dt * k);
const LITE = matchMedia('(pointer:coarse)').matches;
const CALM = matchMedia('(prefers-reduced-motion: reduce)').matches;
const VIEW = { yaw: 0, el: 1.08 }; // 最初の向き
const LIMIT = { yaw: 0.8, lo: 0.5, hi: PI / 2 - 0.002 };

const X = (s) => (s & 7) - 3.5;
const Z = (s) => 3.5 - (s >> 3); // 白が手前

/* ---------- 駒の形 ---------- */
const SEG = LITE ? 28 : 44;
/** 部品の色の濃さを決めて、つなげられる形にそろえる。 */
function part(g, tone = 1) {
  const out = g.index ? g.toNonIndexed() : g;
  out.deleteAttribute('uv');
  out.setAttribute('color', new THREE.BufferAttribute(new Float32Array(out.attributes.position.count * 3).fill(tone), 3));
  return out;
}
const lathe = (pts) => part(new THREE.LatheGeometry(pts.map(([r, y]) => new THREE.Vector2(r, y)), SEG));
const ball = (r, x, y, z, tone) => part(new THREE.SphereGeometry(r, 20, 14).translate(x, y, z), tone);
const box = (w, h, d, x, y, z, tone) => part(new THREE.BoxGeometry(w, h, d).translate(x, y, z), tone);
const foot = (r) => [[0, 0], [r - 0.01, 0], [r, 0.02], [r, 0.07], [r - 0.03, 0.1], [r - 0.05, 0.11], [r - 0.045, 0.14], [r - 0.09, 0.18]];

function shapes() {
  const pawn = [lathe([...foot(0.28), [0.13, 0.26], [0.1, 0.36], [0.095, 0.43], [0.165, 0.45], [0.17, 0.47], [0.15, 0.495], [0.08, 0.51]]), ball(0.15, 0, 0.62, 0)];

  const rook = [lathe([...foot(0.31), [0.185, 0.27], [0.165, 0.5], [0.17, 0.55], [0.25, 0.61], [0.255, 0.64], [0.255, 0.74], [0.17, 0.74], [0.17, 0.7], [0, 0.7]])];
  for (let i = 0; i < 6; i++) {
    const a = (i / 6) * PI * 2, w = 0.36, s = new THREE.Shape();
    s.absarc(0, 0, 0.255, a - w, a + w, false);
    s.absarc(0, 0, 0.17, a + w, a - w, true);
    rook.push(part(new THREE.ExtrudeGeometry(s, { depth: 0.11, bevelEnabled: false, curveSegments: 6 }).rotateX(-PI / 2).translate(0, 0.735, 0)));
  }

  const bishop = [
    lathe([...foot(0.3), [0.14, 0.29], [0.1, 0.45], [0.095, 0.56], [0.18, 0.585], [0.185, 0.605], [0.17, 0.63], [0.1, 0.65], [0.15, 0.72], [0.165, 0.79], [0.145, 0.87], [0.09, 0.96], [0.04, 1.01], [0, 1.02]]),
    ball(0.047, 0, 1.045, 0),
    part(new THREE.BoxGeometry(0.035, 0.2, 0.36).rotateZ(-0.55).translate(0.075, 0.88, 0), 0.25),
  ];

  const queen = [
    lathe([...foot(0.33), [0.17, 0.3], [0.12, 0.5], [0.11, 0.73], [0.2, 0.765], [0.205, 0.79], [0.19, 0.815], [0.115, 0.84], [0.135, 0.94], [0.225, 1.1], [0.215, 1.115], [0.17, 1.075], [0.1, 1.11], [0, 1.13]]),
    ball(0.055, 0, 1.17, 0),
  ];
  for (let i = 0; i < 9; i++) queen.push(ball(0.036, Math.cos((i / 9) * PI * 2) * 0.215, 1.12, Math.sin((i / 9) * PI * 2) * 0.215));

  const king = [
    lathe([...foot(0.34), [0.18, 0.31], [0.13, 0.52], [0.12, 0.78], [0.21, 0.815], [0.215, 0.84], [0.2, 0.865], [0.125, 0.89], [0.145, 0.99], [0.215, 1.15], [0.2, 1.18], [0.1, 1.23], [0, 1.245]]),
    box(0.062, 0.24, 0.055, 0, 1.35, 0), box(0.18, 0.06, 0.055, 0, 1.375, 0),
  ];

  // ナイトは、平面の盤と同じ横顔に厚みを付ける
  const s = new THREE.Shape(), u = (x, y) => [(x - 49) * 0.0112, (80 - y) * 0.0124];
  const curve = (...p) => s.bezierCurveTo(...u(p[0], p[1]), ...u(p[2], p[3]), ...u(p[4], p[5]));
  s.moveTo(...u(34, 80));
  curve(33, 64, 46, 59, 48, 46); curve(42, 51, 37, 50, 33, 54); curve(30, 58, 26, 59, 23, 55);
  curve(20, 52, 21, 47, 25, 43); curve(30, 37, 31, 31, 38, 26);
  s.lineTo(...u(37, 14)); s.lineTo(...u(48, 21));
  curve(66, 22, 75, 41, 71, 80);
  const T = 0.13, B = 0.05, head = new THREE.ExtrudeGeometry(s, { depth: T, bevelEnabled: true, bevelThickness: B, bevelSize: 0.03, bevelSegments: 4, curveSegments: 14 });
  const [ex, ey] = u(41, 34), side = T / 2 + B;
  const knight = [lathe([...foot(0.31), [0.2, 0.2], [0, 0.2]]), part(head.translate(0, 0.17, -T / 2)), ball(0.024, ex, ey + 0.17, side - 0.004, 0.2), ball(0.024, ex, ey + 0.17, -side + 0.004, 0.2)];
  for (const z of [1, -1]) for (let i = 0; i < 4; i++) { // たてがみ
    const [x, y] = u(59 + i * 3.1, 32 + i * 10);
    knight.push(part(new THREE.BoxGeometry(0.1, 0.018, 0.012).rotateZ(-0.5 + i * 0.09).translate(x, y + 0.17, z * (side + 0.001)), 0.45));
  }
  return Object.fromEntries(Object.entries({ p: pawn, r: rook, b: bishop, q: queen, k: king, n: knight }).map(([k, v]) => [k, mergeGeometries(v).scale(1.12, 1.12, 1.12)]));
}

/* ---------- 絵で作る模様 ---------- */
function canvasTexture(w, h, draw) {
  const c = document.createElement('canvas');
  c.width = w; c.height = h;
  draw(c.getContext('2d'));
  const t = new THREE.CanvasTexture(c);
  t.colorSpace = THREE.SRGBColorSpace; t.anisotropy = 8;
  return t;
}
function grain(x, w, h, n, dark, light, strength) {
  for (let i = 0; i < n; i++) {
    const y = Math.random() * h, a = Math.random() * h * 0.02, p = Math.random() * 6;
    x.strokeStyle = Math.random() < 0.5 ? dark : light;
    x.globalAlpha = strength * (0.4 + Math.random());
    x.lineWidth = 0.5 + Math.random() * h * 0.007;
    x.beginPath();
    for (let k = 0; k <= 24; k++) x.lineTo((k / 24) * w, y + Math.sin((k / 24) * PI * 2 + p) * a);
    x.stroke();
  }
  x.globalAlpha = 1;
}
const letter = (text) => canvasTexture(128, 128, (x) => {
  x.fillStyle = '#ecd9c0'; x.font = '700 80px "Yu Gothic UI","Hiragino Sans",system-ui,sans-serif';
  x.textAlign = 'center'; x.textBaseline = 'middle'; x.fillText(text, 64, 68);
});

/** frame の中に3Dの盤を作る。cb: pick(マス) drop(元,先) canGrab(マス) turned(向きが変わっているか) lost() */
export function create(frame, cb) {
  const R = new THREE.WebGLRenderer({ antialias: true, alpha: true }), cv = R.domElement;
  cv.id = 'view3d'; cv.ariaHidden = 'true';
  cv.style.display = ''; // three.js が付ける display:block を外し、平面の盤への切り替えを CSS に任せる
  frame.append(cv);
  R.setPixelRatio(Math.min(devicePixelRatio, 2));
  R.toneMapping = THREE.NeutralToneMapping;
  R.shadowMap.enabled = true; R.shadowMap.type = THREE.PCFSoftShadowMap;
  const scene = new THREE.Scene(), camera = new THREE.PerspectiveCamera(28, 1, 0.1, 100);
  const pm = new THREE.PMREMGenerator(R);
  scene.environment = pm.fromScene(new RoomEnvironment(), 0.04).texture; scene.environmentIntensity = 0.42; pm.dispose();
  const sun = new THREE.DirectionalLight(0xfff0dc, 1.9);
  sun.castShadow = true; sun.shadow.mapSize.setScalar(LITE ? 1024 : 2048);
  sun.shadow.radius = 4; sun.shadow.bias = -0.0004; sun.shadow.normalBias = 0.02;
  Object.assign(sun.shadow.camera, { left: -7, right: 7, top: 7, bottom: -7, near: 1, far: 34 });
  scene.add(sun, sun.target, new THREE.HemisphereLight(0xffffff, 0x8a9088, 0.3));

  /* カメラ: 盤と奥の駒が全部入る、一番近い所に置く */
  const points = [];
  for (const x of [-4.62, 4.62]) for (const z of [-4.62, 4.62]) points.push(V3(x, -0.5, z), V3(x, 0.08, z));
  for (const x of [-3.8, 3.8]) for (const z of [-3.6, 3.6]) points.push(V3(x, 1.45, z));
  const center = V3(0, 0, 0), cur = { ...VIEW }, goal = { ...VIEW };
  let base = 0, dirty = 2, last = performance.now();
  const wake = () => { dirty = 2; };
  function aim() {
    const dir = V3(Math.sin(cur.yaw) * Math.cos(cur.el), Math.sin(cur.el), Math.cos(cur.yaw) * Math.cos(cur.el)), t = Math.tan((14 * PI) / 180);
    const q = new THREE.Quaternion().setFromEuler(new THREE.Euler(-cur.el, cur.yaw, 0, 'YXZ')), inv = q.clone().invert();
    // 上下左右の余白が同じになるよう、見る中心もずらす
    const local = points.map((p) => p.clone().sub(center).applyQuaternion(inv));
    let d = 0, sx = 0, sy = 0;
    for (let n = 0; n < 6; n++) {
      d = 0;
      for (const v of local) d = Math.max(d, v.z + Math.abs(v.y - sy) / t, v.z + Math.abs(v.x - sx) / (t * camera.aspect));
      const ys = local.map((v) => (v.y - sy) / (d - v.z)), xs = local.map((v) => (v.x - sx) / (d - v.z));
      sy += ((Math.max(...ys) + Math.min(...ys)) / 2) * d; sx += ((Math.max(...xs) + Math.min(...xs)) / 2) * d;
    }
    camera.quaternion.copy(q);
    camera.position.copy(center).addScaledVector(dir, d * 1.015).add(V3(sx, sy, 0).applyQuaternion(q));
    camera.updateMatrixWorld();
    // 光は、いつも見ている側の左奥から
    sun.position.set(-6, 12, -4).applyAxisAngle(V3(0, 1, 0), cur.yaw);
  }
  const size = () => {
    const w = frame.clientWidth, h = frame.clientHeight;
    if (!w || !h) return;
    camera.aspect = w / h; camera.updateProjectionMatrix();
    R.setSize(w, h, false); aim(); wake();
  };
  new ResizeObserver(size).observe(frame);

  /* 盤 */
  const mesh = (g, m, x = 0, y = 0, z = 0) => { const o = new THREE.Mesh(g, m); o.position.set(x, y, z); o.castShadow = o.receiveShadow = true; scene.add(o); return o; };
  const wood = new THREE.MeshStandardMaterial({ roughness: 0.42, map: canvasTexture(1024, 256, (x) => { x.fillStyle = '#5a3420'; x.fillRect(0, 0, 1024, 256); grain(x, 1024, 256, 130, '#2c150a', '#7c4d2f', 0.18); }) });
  for (let i = 0; i < 4; i++) {
    const o = mesh(new RoundedBoxGeometry(i % 2 ? 8.1 : 9.24, 0.55, 0.57, 4, 0.09), wood);
    o.rotation.y = (i * PI) / 2;
    o.position.set([0, 4.335, 0, -4.335][i], -0.2, [4.335, 0, -4.335, 0][i]);
  }
  const N = LITE ? 1024 : 2048;
  const top = canvasTexture(N, N, (x) => {
    const u = N / 8.1, o = u * 0.05;
    x.fillStyle = '#3a2114'; x.fillRect(0, 0, N, N);
    for (let r = 0; r < 8; r++) for (let f = 0; f < 8; f++) {
      const light = (r + f) % 2 === 0;
      x.save();
      x.translate(o + f * u, o + r * u); x.beginPath(); x.rect(0, 0, u, u); x.clip();
      x.fillStyle = light ? '#c9ab7c' : '#4f7766'; x.fillRect(0, 0, u, u);
      grain(x, u, u, 16, light ? '#8a6b3e' : '#264539', light ? '#e8d2a6' : '#7ea392', 0.14);
      x.restore();
    }
  });
  mesh(new THREE.BoxGeometry(8.1, 0.4, 8.1), new THREE.MeshStandardMaterial({ map: top, roughness: 0.5 }), 0, -0.2);
  mesh(new THREE.PlaneGeometry(40, 40).rotateX(-PI / 2), new THREE.ShadowMaterial({ opacity: 0.3 }), 0, -0.5).castShadow = false;

  // マスの名前。手前から読めるように、白側用と黒側用を作って切り替える
  const names = [0, 1].map((black) => {
    const g = new THREE.Group();
    for (let i = 0; i < 8; i++) {
      const add = (text, x, z) => {
        const o = new THREE.Mesh(new THREE.PlaneGeometry(0.36, 0.36).rotateX(-PI / 2), new THREE.MeshBasicMaterial({ map: letter(text), transparent: true, toneMapped: false }));
        o.position.set(x, 0.08, z); g.add(o);
      };
      add('abcdefgh'[black ? 7 - i : i], i - 3.5, 4.335);
      add(String(black ? 8 - i : i + 1), -4.335, 3.5 - i);
    }
    g.rotation.y = black * PI; g.visible = !black; scene.add(g);
    return g;
  });

  /* マスの印 */
  const mark = (g, color, opacity, y) => {
    const m = new THREE.MeshBasicMaterial({ color, transparent: true, opacity, depthWrite: false, toneMapped: false });
    const o = new THREE.Mesh(g, m); o.position.y = y; o.visible = false; scene.add(o); return o;
  };
  const put = (o, s) => { o.visible = s >= 0; if (s >= 0) { o.position.x = X(s); o.position.z = Z(s); } };
  const square = new THREE.PlaneGeometry(1, 1).rotateX(-PI / 2);
  const lastMarks = [0, 1].map(() => mark(square, 0xe0b52e, 0.5, 0.004));
  const chosen = mark(square, 0xf0982a, 0.75, 0.006), danger = mark(square, 0xe0341f, 0.7, 0.006), over = mark(new THREE.RingGeometry(0.6, 0.69, 4, 1, PI / 4).rotateX(-PI / 2), 0xffffff, 0.95, 0.012);
  const dotG = new THREE.CircleGeometry(0.14, 28).rotateX(-PI / 2), ringG = new THREE.RingGeometry(0.385, 0.47, 40).rotateX(-PI / 2);
  const dots = Array.from({ length: 64 }, (_, s) => { const o = mark(dotG, 0x10261e, 0.55, 0.008); put(o, s); o.visible = false; return o; });

  /* 駒 */
  const GEO = shapes();
  const MAT = {
    w: new THREE.MeshPhysicalMaterial({ color: 0xf7f0dd, roughness: 0.34, clearcoat: 0.45, clearcoatRoughness: 0.3, vertexColors: true }),
    b: new THREE.MeshPhysicalMaterial({ color: 0x34383d, roughness: 0.38, clearcoat: 0.45, clearcoatRoughness: 0.32, vertexColors: true }),
  };
  let men = new Map(); // マス → {o, ch, s, move}
  const going = [];
  let info = null, hover = -1, held = null;
  function man(ch, x, z) {
    const o = mesh(GEO[ch.toLowerCase()], MAT[ch < 'a' ? 'w' : 'b'], x, 0, z);
    // ナイトは横顔が少し見える向き、ほかは正面
    o.rotation.y = ch < 'a' ? 0 : PI;
    if (ch.toLowerCase() === 'n') o.rotation.y += -0.55;
    return o;
  }
  const settle = (m, s) => { // いまの位置から s へ動かす
    const from = m.o.position.clone(), far = Math.hypot(X(s) - from.x, Z(s) - from.z);
    m.s = s;
    m.move = CALM ? null : { from, t: 0, time: 0.16 + far * 0.035, lift: from.y > 0.05 ? 0 : m.ch.toLowerCase() === 'n' ? 1.1 : 0.12 };
    if (CALM) m.o.position.set(X(s), 0, Z(s));
    return m.move?.time ?? 0;
  };

  function step(dt) {
    let busy = false;
    for (const m of men.values()) {
      if (m === held?.man || !m.move) continue;
      busy = true;
      const v = m.move; v.t = Math.min(1, v.t + dt / v.time);
      const e = v.t * v.t * (3 - 2 * v.t);
      m.o.position.set(v.from.x + (X(m.s) - v.from.x) * e, v.from.y * (1 - e) + Math.sin(v.t * PI) * v.lift, v.from.z + (Z(m.s) - v.from.z) * e);
      if (v.t >= 1) m.move = null;
    }
    for (let i = going.length - 1; i >= 0; i--) {
      const g = going[i]; busy = true;
      if ((g.wait -= dt) > 0) continue;
      g.k -= dt * 7;
      if (g.k <= 0) { g.o.removeFromParent(); going.splice(i, 1); } else { g.o.scale.setScalar(g.k); g.o.position.y = (1 - g.k) * 0.5; }
    }
    if (held) {
      const p = held.man.o.position, k = CALM ? 1 : damp(dt, 26), dx = held.x - p.x, dz = held.z - p.z, dy = 0.32 - p.y;
      p.x += dx * k; p.z += dz * k; p.y += dy * k;
      if (Math.abs(dx) + Math.abs(dz) + Math.abs(dy) > 0.002) busy = true;
    }
    const target = held ? held.over : hover;
    put(over, info && info.targets.has(target) ? target : -1);
    cv.style.cursor = held ? 'grabbing' : info && (info.targets.has(hover) || (hover >= 0 && cb.canGrab(hover))) ? 'pointer' : 'default';
    return busy;
  }

  /* 押した場所 → マス。背の高い駒は奥のマスに重なって見えるので、駒そのものも調べる */
  const ray = new THREE.Raycaster(), floor = new THREE.Plane(V3(0, 1, 0), 0);
  const cast = (e) => { const b = cv.getBoundingClientRect(); ray.setFromCamera(new THREE.Vector2(((e.clientX - b.left) / b.width) * 2 - 1, 1 - ((e.clientY - b.top) / b.height) * 2), camera); };
  const onFloor = () => ray.ray.intersectPlane(floor, V3(0, 0, 0));
  const ground = () => { const h = onFloor(); if (!h) return -1; const f = Math.floor(h.x + 4), r = Math.floor(4 - h.z); return f >= 0 && f < 8 && r >= 0 && r < 8 ? r * 8 + f : -1; };
  function find(e) {
    cast(e);
    const list = [...men.values()], hit = ray.intersectObjects(list.map((m) => m.o), false)[0];
    const s = hit ? list.find((m) => m.o === hit.object).s : -1, g = ground();
    if (!info) return -1;
    if (info.targets.has(s)) return s;
    if (info.targets.has(g)) return g;
    return s >= 0 && (cb.canGrab(s) || !cb.canGrab(g)) ? s : g;
  }
  let drag = null;
  cv.addEventListener('pointerdown', (e) => {
    if (e.button || drag) return;
    const s = find(e), target = info?.targets.has(s);
    // 指せる先に重なっている自分の駒も、引っぱれば持ち上がる
    drag = { id: e.pointerId, x: e.clientX, y: e.clientY, yaw: goal.yaw, el: goal.el, s, grab: !target && s >= 0 && cb.canGrab(s), on: false };
    if (e.pointerType !== 'touch' || drag.grab) cv.setPointerCapture(e.pointerId);
  });
  cv.addEventListener('pointermove', (e) => {
    if (drag?.id === e.pointerId) {
      const dx = e.clientX - drag.x, dy = e.clientY - drag.y;
      if (!drag.on && Math.hypot(dx, dy) > 8) {
        drag.on = true; hover = -1;
        if (drag.grab && cb.canGrab(drag.s) && men.has(drag.s)) { const m = men.get(drag.s); held = { man: m, x: X(m.s), z: Z(m.s), over: -1 }; m.move = null; cb.lift(drag.s); }
      }
      if (!drag.on) return;
      if (held) { cast(e); const h = onFloor(); if (h) { held.x = clamp(h.x, -5, 5); held.z = clamp(h.z, -5, 5); } held.over = ground(); }
      else if (!drag.grab) {
        goal.yaw = base + clamp(drag.yaw - base - dx * 0.006, -LIMIT.yaw, LIMIT.yaw);
        if (e.pointerType !== 'touch') goal.el = clamp(drag.el + dy * 0.006, LIMIT.lo, LIMIT.hi);
        cb.turned(true);
      }
      wake();
    } else if (e.pointerType === 'mouse') { hover = find(e); wake(); }
  });
  function letGo(drop) {
    const h = held; held = null; wake();
    if (!h) return;
    if (men.get(h.man.s) === h.man) settle(h.man, h.man.s); // 指せなければ元のマスへ戻る。指せたら sync が行き先を変える
    cb.drop(h.man.s, drop ? h.over : -1);
  }
  cv.addEventListener('pointerup', (e) => {
    if (drag?.id !== e.pointerId) return;
    const d = drag; drag = null;
    if (held) letGo(true); else if (!d.on && d.s >= 0) cb.pick(d.s);
  });
  cv.addEventListener('pointercancel', (e) => { if (drag?.id === e.pointerId) { drag = null; letGo(false); } });
  cv.addEventListener('pointerleave', () => { hover = -1; wake(); });
  // 駒を引っぱっている間だけ、ページが上下に動かないようにする
  cv.addEventListener('touchmove', (e) => { if (drag?.grab && e.cancelable) e.preventDefault(); }, { passive: false });
  cv.addEventListener('webglcontextlost', () => { R.setAnimationLoop(null); cv.remove(); cb.lost(); });

  size(); aim();
  R.setAnimationLoop((now) => {
    const dt = Math.min(0.05, (now - last) / 1000); last = now;
    if (dt <= 0 || !cv.clientWidth) return;
    if (Math.abs(goal.yaw - cur.yaw) + Math.abs(goal.el - cur.el) > 1e-4) {
      const k = CALM ? 1 : damp(dt, 8);
      cur.yaw += (goal.yaw - cur.yaw) * k; cur.el += (goal.el - cur.el) * k;
      aim(); wake();
    }
    if (dirty > 0) { if (step(dt)) wake(); R.render(scene, camera); dirty--; }
  });

  /** 最初の視点に戻す。 */
  function reset() { goal.yaw = base; goal.el = VIEW.el; cb.turned(false); wake(); }

  return {
    camera, goal, wake, reset,
    /** 局面に合わせる。next: {pieces, last:[元,先], targets:Set, selected, check, flipped} */
    sync(next) {
      const turned = !info || info.flipped !== next.flipped;
      info = next;
      if (turned) {
        base = next.flipped ? PI : 0;
        reset();
        names.forEach((g, i) => { g.visible = i === +next.flipped; });
        if (men.size === 0) { Object.assign(cur, goal); aim(); }
      }
      // 前の局面との違いから、動いた駒・取られた駒・新しく現れた駒を見つける
      const old = men, now = new Map(), free = [];
      for (const [s, m] of old) if (next.pieces[s] === m.ch) now.set(s, m); else free.push(m);
      let wait = 0;
      const need = next.pieces.map((ch, s) => ({ ch, s })).filter(({ ch, s }) => ch && !now.has(s));
      const take = (test) => { const i = free.findIndex(test); return i < 0 ? null : free.splice(i, 1)[0]; };
      for (const { ch, s } of need) {
        let m = s === next.last[1] && take((f) => f.ch === ch && f.s === next.last[0]) || take((f) => f.ch === ch);
        if (m) wait = Math.max(wait, settle(m, s));
        else if (s === next.last[1] && (m = take((f) => f.s === next.last[0]))) { // 昇格
          const { x, z } = m.o.position; m.o.removeFromParent();
          m = { o: man(ch, x, z), ch, s, move: null }; wait = Math.max(wait, settle(m, s));
        } else m = { o: man(ch, X(s), Z(s)), ch, s, move: null };
        now.set(s, m);
      }
      if (held && !now.has(held.man.s)) { held = null; }
      for (const m of free) going.push({ o: m.o, k: CALM ? 0 : 1, wait: wait * 0.7 });
      men = now;
      put(lastMarks[0], next.last[0]); put(lastMarks[1], next.last[1]);
      put(chosen, next.selected); put(danger, next.check);
      dots.forEach((o, s) => { o.visible = next.targets.has(s); o.geometry = next.pieces[s] ? ringG : dotG; });
      wake();
    },
  };
}
