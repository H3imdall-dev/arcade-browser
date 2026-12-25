// 3D models (GLB, glTF) of the chains, drawn for the wallet and the inscription page. Built into ui/model.js:
//   cd <a folder with three installed> && npx esbuild "<here>/model.js" --bundle --minify --format=iife --outfile="<ui>/model.js"
// The file is a stranger's: only what is inside it is read, never an address it names.
import * as THREE from 'three';
import { GLTFLoader } from 'three/examples/jsm/loaders/GLTFLoader.js';
import { OrbitControls } from 'three/examples/jsm/controls/OrbitControls.js';
import { RoomEnvironment } from 'three/examples/jsm/environments/RoomEnvironment.js';

const MOST = 60e6;

/** A .gltf with its one buffer inside it, as a GLB: its data: address isn't fetched. */
function pack(buf) {
  if (new DataView(buf).getUint32(0, true) === 0x46546c67) return buf;
  const j = JSON.parse(new TextDecoder().decode(buf));
  const m = (j.buffers || []).length === 1 && /^data:[^,]*;base64,(.*)$/s.exec(j.buffers[0].uri || '');
  if (!m) throw new Error('parts of this model are in other files');
  const bin = Uint8Array.from(atob(m[1]), (c) => c.charCodeAt(0));
  delete j.buffers[0].uri;
  const pad = (n) => (4 - (n % 4)) % 4, text = new TextEncoder().encode(JSON.stringify(j));
  const a = text.length + pad(text.length), b = bin.length + pad(bin.length);
  const out = new Uint8Array(12 + 8 + a + 8 + b), d = new DataView(out.buffer);
  [0x46546c67, 2, out.length, a, 0x4e4f534a].forEach((v, i) => d.setUint32(i * 4, v, true));
  out.fill(32, 20, 20 + a);
  out.set(text, 20);
  d.setUint32(20 + a, b, true);
  d.setUint32(24 + a, 0x004e4942, true);
  out.set(bin, 28 + a);
  return out.buffer;
}

async function read(buf) {
  if (buf.byteLength < 20 || buf.byteLength > MOST) throw new Error('this model is too big to show');
  const man = new THREE.LoadingManager();
  man.setURLModifier((u) => (/^(blob|data):/.test(u) ? u : 'data:,'));
  let g;
  try { g = await new GLTFLoader(man).parseAsync(pack(buf), ''); } catch (e) {
    throw new Error(/draco|meshopt|ktx2|basisu/i.test(String(e)) ? 'this model is compressed in a way that can’t be shown here' : 'this model can’t be read');
  }
  const o = g.scene || g.scenes[0];
  if (!o) throw new Error('this model is empty');
  // Its middle at the middle, its corner to corner 1, whatever it was made in.
  const box = new THREE.Box3().setFromObject(o), size = box.getSize(new THREE.Vector3()), mid = box.getCenter(new THREE.Vector3());
  const most = size.length();
  if (!(most > 0) || !Number.isFinite(most)) throw new Error('this model is empty');
  const root = new THREE.Group();
  o.position.sub(mid);
  root.add(o);
  root.scale.setScalar(1 / most);
  return { root, clips: g.animations || [], o };
}

function stage(model, w, h) {
  const r = new THREE.WebGLRenderer({ antialias: true, alpha: true, preserveDrawingBuffer: true });
  r.toneMapping = THREE.NeutralToneMapping;
  r.setSize(w, h, false);
  const scene = new THREE.Scene(), env = new THREE.PMREMGenerator(r);
  scene.environment = env.fromScene(new RoomEnvironment(), 0.04).texture;
  scene.environmentIntensity = 0.75;
  const sun = new THREE.DirectionalLight(0xffffff, 1.2);
  sun.position.set(2, 3, 4);
  scene.add(sun, model.root);
  const cam = new THREE.PerspectiveCamera(35, w / h, 0.01, 100);
  cam.position.set(0.9, 0.55, 1.75);
  cam.lookAt(0, 0, 0);
  return { r, scene, cam, end() {
    model.root.traverse((x) => { if (x.geometry) x.geometry.dispose(); for (const m of [].concat(x.material || [])) { for (const t of Object.values(m)) if (t && t.isTexture) t.dispose(); m.dispose(); } });
    env.dispose(); r.dispose(); r.forceContextLoss();
  } };
}

window.MODEL = {
  /** A picture of it, `px` wide and high: a data: address. */
  async still(buf, px) {
    const s = stage(await read(buf), px, px);
    try { s.r.render(s.scene, s.cam); return s.r.domElement.toDataURL('image/png'); } finally { s.end(); }
  },
  /** Shows it in `el`, turned by hand, its first animation playing. The function returned takes it away. */
  async view(el, buf) {
    const m = await read(buf), at = () => [Math.max(1, el.clientWidth), Math.max(1, el.clientHeight)];
    const s = stage(m, ...at()), cv = s.r.domElement;
    s.r.setPixelRatio(Math.min(2, devicePixelRatio || 1));
    cv.style.cssText = 'width:100%;height:100%;display:block;touch-action:none';
    el.replaceChildren(cv);
    const turn = new OrbitControls(s.cam, cv);
    Object.assign(turn, { enableDamping: true, enablePan: false, autoRotate: true, autoRotateSpeed: 1.6, minDistance: 0.5, maxDistance: 6 });
    turn.addEventListener('start', () => (turn.autoRotate = false));
    const mix = m.clips.length ? new THREE.AnimationMixer(m.o) : null, clock = new THREE.Clock();
    if (mix) mix.clipAction(m.clips[0]).play();
    let was = '', on = true;
    const end = () => { if (!on) return; on = false; s.r.setAnimationLoop(null); turn.dispose(); s.end(); };
    s.r.setAnimationLoop(() => {
      if (!cv.isConnected) return end();
      const [w, h] = at(), k = w + 'x' + h;
      if (k !== was) { was = k; s.r.setSize(w, h, false); s.cam.aspect = w / h; s.cam.updateProjectionMatrix(); }
      if (mix) mix.update(clock.getDelta());
      turn.update();
      s.r.render(s.scene, s.cam);
    });
    return end;
  },
};
