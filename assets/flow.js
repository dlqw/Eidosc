// A seeded point cloud keeps the same silhouette at rest and in motion.
// All coordinates below are relative to a 720-unit square on the right of the hero.
const canvas = document.querySelector('#flow')
const ctx = canvas.getContext('2d')
const control = document.querySelector('#motion')
const reduce = matchMedia('(prefers-reduced-motion: reduce)')
let paused = reduce.matches
let visible = true,
  frame = 0,
  phase = 0,
  then = 0,
  tracers = []
let unit, originX, originY, dark
const still = document.createElement('canvas')
const ink = still.getContext('2d')
const TAU = Math.PI * 2
let seed
function random() {
  seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0
  return seed / 4294967296
}
const spread = () => random() + random() + random() + random() - 2
function bezier(points, t) {
  const p = points,
    u = 1 - t,
    a = u * u * u,
    b = 3 * u * u * t,
    c = 3 * u * t * t,
    d = t * t * t
  return [a * p[0] + b * p[2] + c * p[4] + d * p[6], a * p[1] + b * p[3] + c * p[5] + d * p[7]]
}
const mainCurve = [160, 142, 321, -10, 359, 683, 569, 502]
const legCurve = [92, 558, 235, 557, 277, 391, 347, 306]
const inlet = [-540, 835, -53, 461, 234, 706, 351, 296]
const outlet = [382, 397, 554, 817, 745, 216, 1100, 347]
const strand = [-500, 612, 186, 1074, 479, 282, 1120, 222]
const high = [116, 197, 343, -159, 414, 721, 978, 19]
function at(curve, t, offset) {
  const [x, y] = bezier(curve, t)
  const [x1, y1] = bezier(curve, t + 0.0001)
  const length = Math.hypot(x1 - x, y1 - y)
  return [x + ((y - y1) * offset) / length, y + ((x1 - x) * offset) / length]
}
function dot(context, x, y, size, alpha, color) {
  context.globalAlpha = Math.min(1, alpha)
  context.fillStyle = color
  const width = Math.max(1, Math.round(size * unit))
  context.fillRect(Math.round(x * unit + originX), Math.round(y * unit + originY), width, width)
}
const bright = ['#e7fffb', '#87ffdc', '#2df5b8', '#00c7ac', '#52e1fa', '#528cfa', '#5670f8']
const deep = ['#004c54', '#006c6c', '#008675', '#04ae84', '#008ba3', '#3651cc', '#2d68c2']
function ribbon(curve, count, steps, radius, power, core) {
  const palette = dark ? bright : deep
  for (let row = 0; row < count; row++) {
    const u = row / count,
      a = TAU * u
    const n = random(),
      start = random(),
      scatter = n > 0.77
    const softness = core ? 1 : 1.6
    const gap = scatter ? 1.5 + random() * 6 : 0.9 + 1.2 * random()
    const freq = curve === mainCurve ? 4.3 : 3.6
    const twist = core ? 0.35 : 0.74
    const width = core ? 0.86 + 0.14 * random() : 0.5 + random() * 0.8
    const stroke = n < 0.16
    for (let i = start; i < steps; i += gap) {
      const t = i / steps
      const envelope = Math.sin(t * Math.PI)
      const rot = a + t * freq
      const z = Math.cos(rot)
      const wave = Math.sin(rot) + twist * Math.sin(a * 2 - t * 5)
      const flutter = core ? 1 + 0.26 * Math.cos(11 * t + 0.7) : 0.7 + 0.55 * Math.sin(8 * t + a * 0.5)
      const edge = core ? Math.min(1, t * 6, (1 - t) * 6) : Math.sin(Math.PI * t)
      const jitter = scatter ? random() * random() * radius * 1.5 : 1.05 * softness
      const f = wave * width * radius * flutter * (core ? 0.53 + 0.47 * edge : 1) + spread() * jitter
      const [x, y] = at(curve, t, f)
      const level = Math.max(
        0,
        Math.min(6, Math.floor(3.3 + 2.3 * Math.sin(rot + 0.4) - 1.22 * z + spread() * 0.5)),
      )
      const opacity =
        power *
        Math.min(1, unit * 0.75 + 0.14) *
        (0.45 + 0.55 * random()) *
        (0.76 + 0.24 * z) *
        (core ? Math.pow(edge, 0.55) : envelope) *
        (scatter ? 0.68 : 1)
      const size = (stroke ? 1.6 : 1) + random() * 0.8
      dot(ink, x + spread() * jitter * 0.65, y, size, opacity, palette[level])
    }
    if (row % 2 === 0) {
      for (let i = 0; i < 6; i++)
        tracers.push({
          curve,
          radius,
          a,
          offset: random(),
          rate: 0.05 + 0.08 * random(),
          power,
          core,
          freq,
          twist,
          width,
        })
    }
  }
}
function create() {
  const { width: w, height: h } = canvas.getBoundingClientRect()
  if (!w || !h) return
  const dpr = Math.min(2, devicePixelRatio || 1)
  dark = document.documentElement.dataset.theme === 'dark'
  still.width = canvas.width = Math.round(w * dpr)
  still.height = canvas.height = Math.round(h * dpr)
  unit = dpr * Math.min(w / (w <= 680 ? 655 : 1335), h / 725, 1.5)
  originX = canvas.width * (w <= 680 ? 0.5 : 0.746) - unit * 350
  originY = canvas.height * (w <= 680 ? 0.5 : 0.53) - unit * 343
  tracers = []
  seed = 87523
  ink.globalCompositeOperation = dark ? 'lighter' : 'source-over'
  for (let i = 0; i < 3700; i++) {
    const x = 370 + spread() * 540,
      y = 335 + spread() * 372
    const a = Math.min(1, (x + 180) / 430)
    if (a > 0)
      dot(ink, x, y, 0.7 + random() ** 4 * 1.6, random() ** 2 * 0.46 * a, dark ? '#92cbd1' : '#00746a')
  }
  ribbon(high, 52, 614, 96, 0.2, false)
  ribbon(strand, 98, 832, 84, 0.35, false)
  ribbon(inlet, 130, 520, 75, 0.5, false)
  ribbon(outlet, 120, 510, 69, 0.58, false)
  ribbon(legCurve, 182, 252, 33, 0.67, true)
  ribbon(mainCurve, 245, 480, 42, 0.58, true)
  ink.globalAlpha = 1
  paint()
}
function paint() {
  ctx.globalCompositeOperation = 'source-over'
  ctx.globalAlpha = 1
  ctx.clearRect(0, 0, canvas.width, canvas.height)
  ctx.drawImage(still, 0, 0)
  ctx.globalCompositeOperation = dark ? 'lighter' : 'source-over'
  for (const b of tracers) {
    const t = (b.offset + phase * b.rate) % 1
    const edge = Math.min(1, t * 6, (1 - t) * 6)
    const rot = b.a + t * b.freq
    const wave = Math.sin(rot) + b.twist * Math.sin(2 * b.a - t * 5)
    const flutter = b.core ? 1 + 0.26 * Math.cos(11 * t + 0.7) : 0.7 + 0.55 * Math.sin(8 * t + b.a * 0.5)
    const [x, y] = at(b.curve, t, wave * b.width * b.radius * flutter * (b.core ? 0.53 + 0.47 * edge : 1))
    dot(
      ctx,
      x,
      y,
      b.core ? 2.5 : 1.9,
      b.power * edge * (0.62 + 0.32 * Math.sin(t * TAU * 4)),
      dark ? '#bbfff0' : '#005a62',
    )
  }
}
function tick(now) {
  if (now - then >= 32) {
    phase += Math.min(0.075, (now - then) / 1000)
    then = now
    paint()
  }
  frame = requestAnimationFrame(tick)
}
function update() {
  cancelAnimationFrame(frame)
  const en = document.documentElement.lang === 'en'
  control.ariaLabel = en ? (paused ? 'Play animation' : 'Pause animation') : paused ? '播放动效' : '暂停动效'
  control.title = control.ariaLabel
  control.dataset.paused = String(paused)
  if (!paused && visible && !document.hidden) frame = requestAnimationFrame(tick)
}
control.onclick = () => {
  paused = !paused
  update()
}
reduce.onchange = () => {
  paused = reduce.matches
  update()
}
new IntersectionObserver((entries) => {
  visible = entries[0].isIntersecting
  update()
}).observe(canvas)
new ResizeObserver(create).observe(canvas)
new MutationObserver(create).observe(document.documentElement, {
  attributes: true,
  attributeFilter: ['data-theme'],
})
document.addEventListener('visibilitychange', update)
update()
