// Ruka is assets/waifu.vrm, shown with three.js and three-vrm. The page drives her through the canvas element:
// data-e is her emotion, the classes "talking" and "thinking" are what she is doing, and
// `mouth` (2-15) is how far her mouth is open. Clicking her fires a "poke" event with the part's name.
import * as T from 'three'
import { GLTFLoader } from '/vendor/loaders/GLTFLoader.js'
import { VRMLoaderPlugin } from '/vendor/three-vrm.module.min.js'

const el = document.getElementById('ruka'), say = document.getElementById('say')
const calm = matchMedia('(prefers-reduced-motion: reduce)').matches
const { damp, lerp, clamp } = T.MathUtils

let renderer
try { renderer = new T.WebGLRenderer({ canvas: el, antialias: true, alpha: true }) } catch (e) {
  say.textContent = 'Browser ini tidak bisa menampilkan 3D (WebGL mati), tapi kita tetap bisa ngobrol.'
  throw e
}
renderer.setPixelRatio(Math.min(devicePixelRatio, 2))

// ---------- model ----------
const loader = new GLTFLoader()
// Her 2048 px textures take about 235 MB unpacked, far more than this small panel can show, so they are shrunk on the way in.
const MAX_TEXTURE = 1024
async function shrink(image) {
  const scale = MAX_TEXTURE / Math.max(image.width, image.height)
  if (scale >= 1) return image
  const small = await createImageBitmap(image, { resizeWidth: Math.round(image.width * scale), resizeHeight: Math.round(image.height * scale), resizeQuality: 'high', premultiplyAlpha: 'none', colorSpaceConversion: 'none' })
  image.close()
  return small
}
loader.register(parser => {
  const images = parser.textureLoader
  if (images.isImageBitmapLoader) {
    const load = images.load.bind(images)
    images.load = (url, done, progress, fail) => load(url, image => shrink(image).then(done, fail), progress, fail)
  }
  return new VRMLoaderPlugin(parser)
})
let vrm
try { vrm = (await loader.loadAsync('/waifu.vrm')).userData.vrm } catch (e) {
  say.textContent = 'Model assets/waifu.vrm gagal dimuat, tapi kita tetap bisa ngobrol.'
  throw e
}
const root = vrm.scene, bone = name => vrm.humanoid.getNormalizedBoneNode(name)
const scene = new T.Scene(), faces = []
scene.add(root)
root.traverse(o => {
  o.frustumCulled = false                               // the culling box ignores the pose, so she would vanish in close-ups
  if (o.morphTargetDictionary) faces.push(o)
})
const TALL = new T.Box3().setFromObject(root).max.y     // includes the ears

const REST = [.285, .9, .05]                            // where her wrists hang (metres: out, up, forward); closer in and her hands sink into the skirt
const spine = bone('spine'), chest = bone('chest'), neck = bone('neck'), head = bone('head')
const arms = [['left', 1], ['right', -1]].map(([name, side]) => {
  const upper = bone(name + 'UpperArm'), fore = bone(name + 'LowerArm'), wrist = bone(name + 'Hand')
  const fingers = ['Index', 'Middle', 'Ring', 'Little'].map(f => ['Proximal', 'Intermediate', 'Distal'].map(j => bone(name + f + j)))
  return { side, upper, fore, wrist, fingers, palm: fingers[1][0], shoulder: upper.getWorldPosition(new T.Vector3()), hand: new T.Vector3(side * REST[0], REST[1], REST[2]), speed: new T.Vector3(), curl: .3 }
})
const UPPER = arms[0].fore.position.length(), FORE = arms[0].wrist.position.length()
// Puts the wrist where it should be and bends the elbow to fit: outward when the hand is low, down along her side when it is near her face.
function reach({ side, upper, fore, shoulder, hand }) {
  const out = new T.Vector3(side, 0, 0), dir = hand.clone().sub(shoulder), d = clamp(dir.length(), .12, UPPER + FORE - .002)
  dir.normalize()
  const along = (UPPER ** 2 - FORE ** 2 + d * d) / (2 * d), bend = Math.sqrt(Math.max(0, UPPER ** 2 - along ** 2))
  const pole = new T.Vector3(side, -lerp(.6, 3, T.MathUtils.smoothstep(hand.y, 1.05, 1.2)), -.5)
  pole.addScaledVector(dir, -pole.dot(dir)).normalize()
  const elbow = dir.clone().multiplyScalar(along).addScaledVector(pole, bend)
  upper.quaternion.setFromUnitVectors(out, elbow.clone().normalize())
  fore.quaternion.setFromUnitVectors(out, dir.multiplyScalar(d).sub(elbow).normalize().applyQuaternion(upper.quaternion.clone().invert()))
}

// ---------- drawn extras: blush, tears and comic marks ----------
const HEAD = .11                                        // head radius in metres; the marks are drawn around a 400x400 head of radius 112
const skull = new T.Group()
skull.position.y = .076
head.add(skull)
function paint(draw) {
  const cv = document.createElement('canvas'); cv.width = cv.height = 512
  const c = cv.getContext('2d'); c.scale(512 / 400, 512 / 400); c.lineCap = 'round'; draw(c)
  const map = new T.CanvasTexture(cv); map.colorSpace = T.SRGBColorSpace
  return map
}
function sticker(draw, size = 400 / 112 * HEAD, depthTest = false) {
  const s = new T.Sprite(new T.SpriteMaterial({ map: paint(draw), depthTest }))
  s.scale.setScalar(size); s.raycast = () => {}; s.visible = false; s.renderOrder = 99
  skull.add(s)
  return s
}
const stroke = (c, d, width, color) => { c.lineWidth = width; c.strokeStyle = color; c.stroke(new Path2D(d)) }
const glow = (c, color) => { const g = c.createRadialGradient(200, 200, 0, 200, 200, 200); g.addColorStop(0, color + 'cc'); g.addColorStop(1, color + '00'); c.fillStyle = g; c.fillRect(0, 0, 400, 400) }

const angry = sticker(c => stroke(c, 'M300 84q2 12-10 12M312 84q-2 12 10 12M300 112q2-12-10-12M312 112q-2-12 10-12', 5, '#c21f3a'))
const shock = sticker(c => stroke(c, 'M338 92l18-16M348 116l24-6M62 92l-18-16M52 116l-24-6', 5, '#3f6fc4'))
const dots = [[322, 62, 6], [342, 48, 7], [364, 32, 8]].map(([x, y, r]) => sticker(c => { c.fillStyle = '#3f6fc4'; c.beginPath(); c.arc(x, y, r, 0, 7); c.fill() }))

const ray = new T.Raycaster()
function onFace(x, y) {                                 // a point just in front of her skin, in skull coordinates
  scene.updateMatrixWorld()
  ray.set(skull.localToWorld(new T.Vector3(x, y, 1)), new T.Vector3(0, 0, -1))
  return new T.Vector3(x, y, 1 - (ray.intersectObjects(faces)[0]?.distance ?? .93) + .004)
}
const blushMap = paint(c => { glow(c, '#ff5f7c'); stroke(c, 'M120 240l45-80M180 240l45-80M240 240l45-80', 14, '#e0455f') })
const cheeks = [-1, 1].map(s => {
  const m = new T.Mesh(new T.PlaneGeometry(.036, .02), new T.MeshBasicMaterial({ map: blushMap, transparent: true, depthWrite: false }))
  m.position.copy(onFace(s * .044, -.046)); m.rotation.y = s * .55; m.raycast = () => {}; m.renderOrder = 98
  skull.add(m)
  return m.material
})
const tears = [-1, 1].map(s => {
  const t = sticker(c => { c.fillStyle = '#7cc8f2'; c.strokeStyle = '#fff'; c.lineWidth = 14; const d = new Path2D('M200 20Q70 220 90 290A112 112 0 0 0 310 290Q330 220 200 20Z'); c.fill(d); c.stroke(d) }, .016, true)
  t.userData.from = onFace(s * .04, -.036)
  return t
})

// ---------- light, floor, camera ----------
const sun = new T.DirectionalLight(0xfff6ee, 2.6)
sun.position.set(-.6, 1.4, 2.4)
scene.add(sun, new T.AmbientLight(0xffffff, .8))
const spot = new T.Mesh(new T.PlaneGeometry(.9, .7).rotateX(-Math.PI / 2), new T.MeshBasicMaterial({ map: paint(c => glow(c, '#5a4064')), transparent: true, opacity: .5, depthWrite: false }))
scene.add(spot)

const camera = new T.PerspectiveCamera(26, 1, .05, 30)
new ResizeObserver(() => {
  const { clientWidth: w, clientHeight: h } = el
  if (!w || !h) return
  renderer.setSize(w, h, false)
  camera.aspect = w / h; camera.updateProjectionMatrix()
}).observe(el)

// ---------- moods ----------
// face = VRoid shapes (Fcl_…). The mouth is separate because speech takes it over.
// ponytail: only VRoid models have these names; use vrm.expressionManager presets for models from elsewhere
// hand = where her left wrist goes and curl = how closed the fingers are; the right hand mirrors it unless `other` is given
const MOOD = {
  neutral: { face: {}, mouth: {}, cheek: 0 },
  smile: { face: { BRW_Fun: 1, EYE_Fun: .5 }, mouth: { MTH_Fun: 1 }, cheek: .15, tilt: .06 },
  laugh: { face: { BRW_Joy: 1, EYE_Joy: 1 }, mouth: { MTH_Joy: 1 }, cheek: .4, nod: -.08, hand: [.07, 1.29, .17], other: [-.1, 1.06, .2], curl: .5 },
  blush: { face: { BRW_Sorrow: .8, EYE_Fun: .4 }, mouth: { MTH_Small: .6, MTH_Up: .5 }, cheek: 1, tilt: -.1, nod: .1, away: .22, gaze: [-5, 5], hand: [.055, 1.27, .17], curl: .9 },
  jealous: { face: { BRW_Angry: 1, EYE_Angry: .8 }, mouth: { MTH_Angry: 1 }, cheek: .5, tilt: -.06, away: -.3, gaze: [6, 0], hand: [.17, 1.03, .05], curl: .8 },
  surprised: { face: { BRW_Surprised: 1, EYE_Surprised: 1 }, mouth: { MTH_Surprised: 1 }, cheek: 0, nod: -.06, hand: [.2, 1.25, .2], curl: .1 },
  cry: { face: { BRW_Sorrow: 1, EYE_Sorrow: 1 }, mouth: { MTH_Sorrow: 1 }, cheek: .3, tilt: .06, nod: .12, hand: [.085, 1.3, .15], curl: 1 },
}
const THINKING = { face: {}, mouth: { MTH_Small: .5 }, cheek: 0, tilt: .1, gaze: [6, -8], hand: [.06, 1.25, .18], other: [-.02, 1.08, .2], curl: .8 }
const TALK = { hand: [.17, 1.08, .2], curl: .3 }           // for moods without a pose of their own: hands come up and move with her voice
const FIDGET = [{ hand: [.05, 1, .22], curl: .5 }, { hand: [.09, 1.2, .2], other: [-.285, .9, .05], curl: .6 }, { hand: [.3, .93, .1], curl: .15 }]
const VOWELS = ['MTH_A', 'MTH_I', 'MTH_U', 'MTH_E', 'MTH_O']
const shapes = Object.fromEntries([...Object.values(MOOD).flatMap(m => Object.keys({ ...m.face, ...m.mouth })), ...VOWELS, 'EYE_Close'].map(n => [n, 0]))
function setShape(name, value) {
  for (const f of faces) { const i = f.morphTargetDictionary['Fcl_' + name]; if (i !== undefined) f.morphTargetInfluences[i] = value }
}

// ---------- mouse, touch and keys ----------
const ZOOM = .35                                        // 0 = face, .35 = half body, 1 = full body
let yaw = 0, yawTo = 0, pitch = .02, pitchTo = .02, zoom = ZOOM, zoomTo = ZOOM, lookX = 0, lookY = 0, hopAt = -9, waveAt = -9, down = null
function partAt(ev) {
  const b = el.getBoundingClientRect()
  ray.setFromCamera(new T.Vector2((ev.clientX - b.left) / b.width * 2 - 1, 1 - (ev.clientY - b.top) / b.height * 2), camera)
  if (arms.some(a => ray.ray.distanceToPoint(a.palm.getWorldPosition(new T.Vector3())) < .06)) return 'hand'   // her hands are thin, so near is enough
  const hit = ray.intersectObject(root)[0]
  if (!hit) return null
  const { skinIndex, skinWeight } = hit.object.geometry.attributes, v = hit.face.a
  const top = [0, 1, 2, 3].reduce((a, i) => skinWeight.getComponent(v, i) > skinWeight.getComponent(v, a) ? i : a)
  const name = hit.object.skeleton.bones[skinIndex.getComponent(v, top)].name
  if (name.includes('RabbitEar')) return 'ear'
  const p = skull.worldToLocal(hit.point.clone())
  if (faces.includes(hit.object) && p.z > 0 && p.y < -.03 && Math.abs(p.x) > .025) return 'cheek'
  return /Head|Hair|Eye/.test(name) ? 'head' : 'body'
}
addEventListener('pointermove', ev => {
  const b = el.getBoundingClientRect()
  lookX = clamp((ev.clientX - b.left - b.width / 2) / 420, -1, 1)
  lookY = clamp((ev.clientY - b.top - b.height * .4) / 420, -1, 1)
  if (!down) return
  if (Math.hypot(ev.clientX - down.x, ev.clientY - down.y) > 6) down.dragged = true
  if (!down.dragged) return
  yawTo += ev.movementX * .01; pitchTo = clamp(pitchTo + ev.movementY * .005, -.08, .7)
})
document.documentElement.addEventListener('pointerleave', () => lookX = lookY = 0)
el.addEventListener('pointerdown', ev => { down = { x: ev.clientX, y: ev.clientY }; el.setPointerCapture(ev.pointerId) })
el.addEventListener('pointercancel', () => down = null)
el.addEventListener('pointerup', ev => {
  const part = down && !down.dragged && partAt(ev)
  down = null
  if (!part) return
  hopAt = now
  if (part === 'hand') waveAt = now
  el.dispatchEvent(new CustomEvent('poke', { detail: part }))
})
el.addEventListener('dblclick', () => { yawTo = Math.round(yawTo / (2 * Math.PI)) * 2 * Math.PI; pitchTo = .02; zoomTo = ZOOM })
el.addEventListener('wheel', ev => { ev.preventDefault(); zoomTo = clamp(zoomTo + ev.deltaY * .001, 0, 1) }, { passive: false })
el.addEventListener('keydown', ev => {
  const turn = { ArrowLeft: -.3, ArrowRight: .3 }[ev.key], near = { ArrowUp: -.15, ArrowDown: .15 }[ev.key]
  if (!turn && !near) return
  ev.preventDefault()
  if (turn) yawTo += turn; else zoomTo = clamp(zoomTo + near, 0, 1)
})

// ---------- every frame ----------
const FRAME = 1 / 32                                    // 30 fps: every second frame of a 60 Hz screen
let now = 0, last = 0, blinkAt = 1, cheek = 0, gx = 0, gy = 0, tilt = 0, nod = 0, turn = 0, loud = 0, fidget = FIDGET[0], fidgetAt = 5
renderer.setAnimationLoop(ms => {
  if (ms / 1000 - last < FRAME) return
  const dt = Math.min(ms / 1000 - last, .05); last = ms / 1000; now += dt
  const thinking = el.classList.contains('thinking'), talking = el.classList.contains('talking')
  const mood = thinking ? THINKING : MOOD[el.dataset.e], idle = calm ? 0 : 1

  yaw = damp(yaw, yawTo, 9, dt); pitch = damp(pitch, pitchTo, 9, dt); zoom = damp(zoom, zoomTo, 9, dt)
  root.rotation.y = yaw
  const hop = clamp((now - hopAt) / .35, 0, 1), giggle = mood === MOOD.laugh ? Math.abs(Math.sin(now * 11)) * .008 : 0
  root.position.y = idle * (Math.sin(Math.PI * hop) * .03 + giggle)

  // Breathing, and a head that follows the pointer and keeps turning back to you while you spin her.
  const side = -Math.sin(yaw), look = mood.gaze ?? [0, 0]
  turn = damp(turn, clamp(lookX * .4 + side * .55, -.7, .7) + (mood.away ?? 0), 6, dt)
  nod = damp(nod, lookY * .2 + (mood.nod ?? 0) + (talking ? idle * Math.sin(now * 7) * .03 : 0), 6, dt)
  tilt = damp(tilt, (mood.tilt ?? 0) + idle * Math.sin(now * .9) * .02, 6, dt)
  spine.rotation.set(0, idle * Math.sin(now * .55) * .03, idle * Math.sin(now * .8) * .02)
  chest.rotation.x = idle * Math.sin(now * 1.6) * .012
  neck.rotation.set(nod * .4, turn * .4, tilt * .4)
  head.rotation.set(nod * .6, turn * .6, tilt * .6)
  gx = damp(gx, clamp(lookX * 7 + side * 4 + look[0], -9, 9), 14, dt); gy = damp(gy, clamp(lookY * 6 + look[1], -8, 8), 14, dt)
  vrm.lookAt.yaw = gx * 10; vrm.lookAt.pitch = gy * 10  // the model maps 90 degrees here to about 10 degrees of eye turn

  // Arms: each hand is on a soft spring, so it swings, overshoots a little and never quite stops.
  if (now > fidgetAt + 3.2) { fidget = FIDGET[Math.floor(Math.random() * FIDGET.length)]; fidgetAt = now + 4 + Math.random() * 6 }
  const waving = now - waveAt < 1.8, resting = calm || now < fidgetAt
  const pose = mood.hand ? mood : talking ? TALK : resting ? { hand: REST } : fidget
  loud = damp(loud, talking ? clamp(((el.mouth ?? 6) - 2) / 9, 0, 1) : 0, 8, dt)
  for (const a of arms) {
    const left = a.side > 0, t = now + (left ? 0 : 1.7), wave = waving && left
    const goal = !left && pose.other ? new T.Vector3(...pose.other) : new T.Vector3(a.side * pose.hand[0], pose.hand[1], pose.hand[2])
    if (wave) goal.set(.3 + Math.sin(now * 12) * .06, 1.4, .12)
    const beat = pose === TALK ? 1 : talking ? .4 : 0      // gestures: bigger when she is louder
    goal.x += idle * (Math.sin(t * 1.1) * .008 + a.side * beat * (Math.sin(t * 2.3) * .02 + loud * .05))
    goal.y += idle * (Math.sin(t * 1.6) * .006 + beat * (Math.sin(t * 3.1) * .025 + loud * .06))
    goal.z += idle * (Math.sin(t * .8) * .014 + beat * Math.sin(t * 2.7) * .02)
    a.speed.addScaledVector(goal.sub(a.hand), 75 * dt).multiplyScalar(Math.exp(-11 * dt))
    a.hand.addScaledVector(a.speed, dt)
    reach(a)
    a.wrist.rotation.set(0, clamp(-a.speed.z * .35, -.5, .5) + idle * Math.sin(t * 1.3) * .05, clamp(-a.speed.y * .45, -.6, .6) + (wave ? Math.sin(now * 12 - .9) * .3 : idle * Math.sin(t * .9) * .06))
    a.curl = damp(a.curl, wave ? .05 : pose.curl ?? .28, 7, dt)
    a.fingers.forEach((joints, i) => joints.forEach(b => b.rotation.z = -a.side * (a.curl * (.8 + i * .13) + idle * Math.sin(t * 1.4 - i * .5) * .05)))
  }
  vrm.update(dt)                                        // poses the bones and swings hair, ears and skirt

  // Face: written after vrm.update, which resets the shapes its own presets use.
  if (now > blinkAt + .2 && Math.random() < dt / 3.5) blinkAt = now
  const blink = calm ? 0 : Math.sin(Math.PI * clamp((now - blinkAt) / .2, 0, 1)) * (1 - shapes.EYE_Joy)
  const open = talking ? clamp(((el.mouth ?? 6) - 2) / 9, 0, 1) : 0, want = { ...mood.face }
  for (const n in mood.mouth) want[n] = mood.mouth[n] * (talking ? .25 : 1)
  const vowel = Math.floor(now * 8) * 3 % 5             // a new mouth shape 8 times a second, sized by the volume
  VOWELS.forEach((n, i) => want[n] = open * ((i === 0 ? .7 : 0) + (i === vowel ? .45 : 0)))
  for (const n in shapes) {
    if (n === 'EYE_Close') { setShape(n, blink); continue }
    shapes[n] = damp(shapes[n], want[n] ?? 0, VOWELS.includes(n) ? 28 : 12, dt)
    setShape(n, n.startsWith('EYE') ? shapes[n] * (1 - blink) : shapes[n])
  }

  cheek = damp(cheek, mood.cheek, 6, dt)
  for (const m of cheeks) m.opacity = cheek
  const crying = !thinking && mood === MOOD.cry
  tears.forEach((s, i) => {
    const t = calm ? .4 : (now / 1.5 + i / 2) % 1
    s.visible = crying; s.position.copy(s.userData.from); s.position.y -= t * .045
    s.material.opacity = Math.min(1, 5 * t, 3 * (1 - t))
  })
  angry.visible = mood === MOOD.jealous; shock.visible = mood === MOOD.surprised
  dots.forEach((d, i) => { d.visible = thinking; d.material.opacity = calm ? 1 : .35 + .65 * Math.max(0, Math.sin(now * 5 - i)) })

  const far = TALL * lerp(.64, 2.31, zoom) * Math.max(1, .62 / camera.aspect), y = TALL * lerp(.855, .51, zoom)
  camera.position.set(0, y + Math.sin(pitch) * far, Math.cos(pitch) * far)
  camera.lookAt(0, y, 0)
  renderer.render(scene, camera)
})
