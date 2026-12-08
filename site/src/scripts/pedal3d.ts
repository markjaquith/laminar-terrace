// A Stream Deck Pedal built from primitives, to scale (mm).
// Width 244 (X), depth 175 (Z), height 49 (Y). One end is tall, with a
// fixed bar across the center; the other is a low rounded nose. Pedals hinge
// at the nose, so pressing drops the tall end.
import * as THREE from "three"
import { RoomEnvironment } from "three/examples/jsm/environments/RoomEnvironment.js"

export type Pedal = "left" | "center" | "right"

const W = 244
const D = 175
const H = 49

// Vertical stack, from the side photo: rubber feet 0–5, a thin flange 5–7.5
// that sticks out past the body, a recessed band 7.5–12, then the pedals.
const FLANGE_Y = 5
const FLANGE_H = 2.5
const BODY_Y = 12
// Body footprint (inside the flange). `zf` runs from the low end (0) to the
// tall end (D).
const BW = 240
const BZ0 = 1.5
const BZ1 = 173.5
const GAP = 2.5
const BAR_FROM = 157 // fixed bar across the tall end of the center pedal
const HINGE_ZF = 8 // pedals pivot at the low end; the tall end drops
const PRESS_ANGLE = THREE.MathUtils.degToRad(1.6)
const SIDE_LIFT = 4 // side pedals stand a little proud of the center

const lerp = (a: number, b: number, t: number) => a + (b - a) * t
/** World Z for a profile coordinate (0 = low end, D = tall end). */
const zw = (zf: number) => zf - D / 2

/** Inner (gap-side) bottom edge of the left side pedal; ~61 mm wide at the
 * tall end, ~47 mm at the low end (top-down photo). */
const sideInner = (zf: number) => -BW / 2 + lerp(46, 60, (zf - BZ0) / (BZ1 - BZ0))
/** The top panels are one planar ramp (side photo): low end to tall end. */
const ramp = (zf: number) => lerp(27, 45, (zf - 11) / (155.5 - 11))

/**
 * How a wall drops from the top panel's edge to the bottom outline: `run` is
 * how far out it flares in plan. Straight walls are planar slopes; round
 * walls curl over (horizontal tangent at the top) and finish with a vertical
 * `foot`.
 */
type Wall = {
	run: number
	/** Curls over from horizontal (nose), finishing with a vertical `foot`. */
	round?: boolean
	foot?: number
	/** Radius (mm) of a rounded crest easing from the top into a straight slope. */
	crest?: number
	/** A 45° chamfer of `run` mm off the top edge, then straight down. */
	bevel?: boolean
}

interface Part {
	/** Bottom outline edges in X (x0 < x1) as functions of depth. */
	x0: (zf: number) => number
	x1: (zf: number) => number
	z0: number
	z1: number
	walls: { x0: Wall; x1: Wall; z0: Wall; z1: Wall }
	/** Bottom-outline corner radii, keyed by the two edges they join. */
	radii: { x0z0: number; x1z0: number; x1z1: number; x0z1: number }
	height: (zf: number) => number
	bottom?: number
}

const PROFILE_N = 12

/** Normalised (horizontal, drop) samples for a wall profile. */
function wallProfile(w: Wall, drop: number): [number, number][] {
	const pts: [number, number][] = []
	const n = PROFILE_N
	if (w.round) {
		const curl = Math.max(0, drop - (w.foot ?? 0)) / drop
		for (let i = 0; i < n - 1; i++) {
			const a = (i / (n - 2)) * (Math.PI / 2)
			pts.push([Math.sin(a), (1 - Math.cos(a)) * curl])
		}
		pts.push([1, 1])
		return pts
	}
	if (w.bevel) {
		const k = Math.min(1, w.run / drop)
		const half = Math.floor(n / 2)
		for (let i = 0; i < half; i++) pts.push([i / (half - 1), (i / (half - 1)) * k])
		for (let i = 1; i <= n - half; i++) pts.push([1, lerp(k, 1, i / (n - half))])
		return pts
	}
	if (w.crest) {
		// Arc from horizontal down to the slope angle, then straight.
		const phi = Math.atan2(drop, w.run)
		const r = w.crest
		const arcN = Math.floor(n / 2)
		for (let i = 0; i < arcN; i++) {
			const a = (i / arcN) * phi
			pts.push([(r * Math.sin(a)) / w.run, (r * (1 - Math.cos(a))) / drop])
		}
		const [h0, d0] = [r * Math.sin(phi), r * (1 - Math.cos(phi))]
		const rest = n - arcN
		for (let i = 0; i < rest; i++) {
			const t = i / (rest - 1)
			pts.push([lerp(h0, w.run, t) / w.run, lerp(d0, drop, t) / drop])
		}
		return pts
	}
	for (let i = 0; i < n; i++) pts.push([i / (n - 1), i / (n - 1)])
	return pts
}

type Pt = [number, number]
type Sample = { bot: Pt; top: Pt; nx: number; nz: number; a: Wall; b: Wall; t: number }

/**
 * Walk the bottom outline and the (separately rounded) top-panel outline in
 * step, so each bottom point pairs with the top point its wall rises to.
 */
function outline(p: Part): Sample[] {
	const corners: Pt[] = [
		[p.x0(p.z0), p.z0],
		[p.x1(p.z0), p.z0],
		[p.x1(p.z1), p.z1],
		[p.x0(p.z1), p.z1],
	]
	const walls = [p.walls.z0, p.walls.x1, p.walls.z1, p.walls.x0]
	const rb = [p.radii.x1z0, p.radii.x1z1, p.radii.x0z1, p.radii.x0z0] // corner at end of edge i
	const normal = (i: number): Pt => {
		const a = corners[i]
		const b = corners[(i + 1) % 4]
		const l = Math.hypot(b[0] - a[0], b[1] - a[1])
		return [(b[1] - a[1]) / l, -(b[0] - a[0]) / l]
	}
	const ns = [0, 1, 2, 3].map(normal)
	// Corner points of the top outline: inward by each edge's run.
	const topCorner = (i: number): Pt => {
		const P = corners[(i + 1) % 4]
		const na = ns[i]
		const nb = ns[(i + 1) % 4]
		const ra = walls[i].run
		const rbn = walls[(i + 1) % 4].run
		const c = na[0] * nb[0] + na[1] * nb[1]
		const ka = (ra - rbn * c) / (1 - c * c)
		const kb = (rbn - ra * c) / (1 - c * c)
		return [P[0] - na[0] * ka - nb[0] * kb, P[1] - na[1] * ka - nb[1] * kb]
	}
	const arc = (P: Pt, na: Pt, nb: Pt, r: number) => {
		const k = r / (1 + na[0] * nb[0] + na[1] * nb[1])
		const c: Pt = [P[0] - (na[0] + nb[0]) * k, P[1] - (na[1] + nb[1]) * k]
		return { c, r }
	}
	const bArcs = [0, 1, 2, 3].map((i) => arc(corners[(i + 1) % 4], ns[i], ns[(i + 1) % 4], rb[i]))
	const tArcs = [0, 1, 2, 3].map((i) => {
		const shrink = (walls[i].run + walls[(i + 1) % 4].run) / 2
		return arc(topCorner(i), ns[i], ns[(i + 1) % 4], Math.max(1.5, rb[i] - shrink))
	})
	const on = (A: { c: Pt; r: number }, n: Pt): Pt => [A.c[0] + n[0] * A.r, A.c[1] + n[1] * A.r]

	const out: Sample[] = []
	for (let i = 0; i < 4; i++) {
		const n = ns[i]
		const prev = (i + 3) % 4
		const b0 = on(bArcs[prev], n)
		const b1 = on(bArcs[i], n)
		const t0 = on(tArcs[prev], n)
		const t1 = on(tArcs[i], n)
		const steps = Math.max(1, Math.ceil(Math.hypot(b1[0] - b0[0], b1[1] - b0[1]) / 4))
		for (let s = 0; s < steps; s++) {
			const t = s / steps
			out.push({
				bot: [lerp(b0[0], b1[0], t), lerp(b0[1], b1[1], t)],
				top: [lerp(t0[0], t1[0], t), lerp(t0[1], t1[1], t)],
				nx: n[0],
				nz: n[1],
				a: walls[i],
				b: walls[i],
				t: 0,
			})
		}
		const nb = ns[(i + 1) % 4]
		const a0 = Math.atan2(n[1], n[0])
		let a1 = Math.atan2(nb[1], nb[0])
		while (a1 < a0) a1 += Math.PI * 2
		const segs = Math.max(4, Math.ceil(bArcs[i].r / 1.2))
		for (let s = 0; s < segs; s++) {
			const t = s / segs
			const ang = lerp(a0, a1, t)
			const d: Pt = [Math.cos(ang), Math.sin(ang)]
			out.push({
				bot: on(bArcs[i], d),
				top: on(tArcs[i], d),
				nx: d[0],
				nz: d[1],
				a: walls[i],
				b: walls[(i + 1) % 4],
				t: (1 - Math.cos(t * Math.PI)) / 2,
			})
		}
	}
	return out
}

/**
 * A pedal (or the fixed end block): a planar top panel ringed by walls that
 * flare out and down to the bottom outline, blending around rounded corners.
 */
function part(p: Part): THREE.BufferGeometry {
	const bottom = p.bottom ?? BODY_Y
	const ring = outline(p)
	const pos: number[] = []
	const idx: number[] = []
	const tops: THREE.Vector2[] = []

	// Walls: one grid, rows around the outline, columns down the profile.
	for (const s of ring) {
		const [tx, tz] = s.top
		const [bx, bz] = s.bot
		const run = Math.hypot(bx - tx, bz - tz)
		const top = p.height(tz)
		const drop = top - bottom
		const pa = wallProfile({ ...s.a, run }, drop)
		const pb = wallProfile({ ...s.b, run }, drop)
		for (let i = 0; i < PROFILE_N; i++) {
			const h = lerp(pa[i][0], pb[i][0], s.t)
			const d = lerp(pa[i][1], pb[i][1], s.t)
			pos.push(lerp(tx, bx, h), top - drop * d, zw(lerp(tz, bz, h)))
		}
		tops.push(new THREE.Vector2(tx, tz))
	}
	const rows = ring.length
	for (let r = 0; r < rows; r++) {
		const r2 = (r + 1) % rows
		for (let i = 0; i < PROFILE_N - 1; i++) {
			const a = r * PROFILE_N + i
			const b = r2 * PROFILE_N + i
			idx.push(a, b, b + 1, a, b + 1, a + 1)
		}
	}
	// Fix winding so walls face outward (check a quad on the first side).
	{
		const v = (k: number) => new THREE.Vector3(pos[k * 3], pos[k * 3 + 1], pos[k * 3 + 2])
		const k0 = Math.floor(PROFILE_N / 2) * 6
		const [a, b, c] = [idx[k0], idx[k0 + 1], idx[k0 + 2]].map(v)
		const n = new THREE.Vector3().subVectors(b, a).cross(new THREE.Vector3().subVectors(c, a))
		if (n.x * ring[0].nx + n.z * ring[0].nz < 0)
			for (let k = 0; k < idx.length; k += 3) [idx[k + 1], idx[k + 2]] = [idx[k + 2], idx[k + 1]]
	}

	// Top panel: separate vertices so its edge stays crisp.
	const base = pos.length / 3
	for (const t of tops) pos.push(t.x, p.height(t.y), zw(t.y))
	for (const [a, b, c] of THREE.ShapeUtils.triangulateShape(tops, [])) {
		const pa = tops[a]
		const pb = tops[b]
		const pc = tops[c]
		// Plan is x/zf and world z follows zf, so "up" is a negative plan cross.
		const cross = (pb.x - pa.x) * (pc.y - pa.y) - (pb.y - pa.y) * (pc.x - pa.x)
		cross < 0 ? idx.push(base + a, base + b, base + c) : idx.push(base + a, base + c, base + b)
	}

	const g = new THREE.BufferGeometry()
	g.setAttribute("position", new THREE.Float32BufferAttribute(pos, 3))
	g.setIndex(idx)
	g.computeVertexNormals()
	return g
}

/** A rounded-rectangle slab in plan, for the flange, band, and feet. */
function slabPlan(
	x0: number,
	x1: number,
	z0: number,
	z1: number,
	rLow: number,
	rHigh: number,
	y: number,
	h: number,
	mat: THREE.Material,
) {
	const s = new THREE.Shape()
	// Shape XY = plan x / -world z.
	const lo = -zw(z0)
	const hi = -zw(z1)
	s.moveTo(x0 + rLow, lo)
	s.lineTo(x1 - rLow, lo)
	s.quadraticCurveTo(x1, lo, x1, lo - rLow)
	s.lineTo(x1, hi + rHigh)
	s.absarc(x1 - rHigh, hi + rHigh, rHigh, 0, -Math.PI / 2, true)
	s.lineTo(x0 + rHigh, hi)
	s.absarc(x0 + rHigh, hi + rHigh, rHigh, -Math.PI / 2, -Math.PI, true)
	s.lineTo(x0, lo - rLow)
	s.quadraticCurveTo(x0, lo, x0 + rLow, lo)
	const g = new THREE.ExtrudeGeometry(s, { depth: h, bevelEnabled: false, curveSegments: 16 })
	g.rotateX(-Math.PI / 2)
	const m = new THREE.Mesh(g, mat)
	m.position.y = y
	return m
}

export interface DebugOptions {
	/** Height as a fraction of width. */
	aspect?: number
	/** Called after setup with handles for the debug page. */
	onReady?(d: {
		THREE: typeof THREE
		scene: THREE.Scene
		camera: THREE.PerspectiveCamera
		renderer: THREE.WebGLRenderer
		root: THREE.Group
		render(): void
	}): void
	/** Disable pointer picking (e.g. when orbit controls own the pointer). */
	noPick?: boolean
}

export const DIMENSIONS = { W, D, H }

export interface PedalView {
	setDown(pedal: Pedal, down: boolean): void
	/** Pixels per millimetre at pedal height, for sizing the foot. */
	pxPerMm(): number
}

export function mountPedal(
	host: HTMLElement,
	canvas: HTMLCanvasElement,
	hooks: { down(p: Pedal): void; up(p: Pedal): void },
	debug: DebugOptions = {},
): PedalView {
	const renderer = new THREE.WebGLRenderer({ canvas, antialias: true, alpha: true })
	renderer.setPixelRatio(Math.min(devicePixelRatio, 2))
	renderer.outputColorSpace = THREE.SRGBColorSpace
	renderer.toneMapping = THREE.ACESFilmicToneMapping

	const scene = new THREE.Scene()
	const pmrem = new THREE.PMREMGenerator(renderer)
	scene.environment = pmrem.fromScene(new RoomEnvironment(), 0.04).texture
	scene.environmentIntensity = 0.22

	const camera = new THREE.PerspectiveCamera(26, 1, 10, 3000)
	camera.position.set(0, 290, 380)
	camera.lookAt(0, 16, 6)

	// Lighting: soft key from the front, neon rims from behind.
	scene.add(new THREE.HemisphereLight(0xb7a8ff, 0x050308, 0.8))
	const key = new THREE.DirectionalLight(0xffffff, 2.6)
	key.position.set(-120, 300, 260)
	scene.add(key)
	const rimV = new THREE.PointLight(0xb56cff, 3.5, 0, 0)
	rimV.position.set(-230, 70, -170)
	scene.add(rimV)
	const rimG = new THREE.PointLight(0x3dff9a, 2.2, 0, 0)
	rimG.position.set(230, 60, -170)
	scene.add(rimG)

	const shell = new THREE.MeshStandardMaterial({ color: 0x1a1820, roughness: 0.6, metalness: 0.05 })
	const dark = new THREE.MeshStandardMaterial({ color: 0x141118, roughness: 0.8 })
	const rubber = new THREE.MeshStandardMaterial({ color: 0x050407, roughness: 1 })

	const root = new THREE.Group()
	// Face the viewer with the low, rounded end.
	root.rotation.y = Math.PI
	scene.add(root)

	// Base: rubber feet, a flange that sticks out past the body, and a
	// recessed band under the pedals.
	for (const x of [-92, 92])
		for (const z of [33, 156]) root.add(slabPlan(x - 15, x + 15, z - 17, z + 17, 5, 5, 0, FLANGE_Y, rubber))
	root.add(slabPlan(-W / 2, W / 2, 0, D, 8, 28, FLANGE_Y, FLANGE_H, dark))
	root.add(slabPlan(-BW / 2 + 1.5, BW / 2 - 1.5, BZ0 + 1.5, BZ1 - 1.5, 10, 24, FLANGE_Y + FLANGE_H, BODY_Y - FLANGE_Y - FLANGE_H, rubber))

	// Plan edges of the three pedals and the bar.
	const leftInner = sideInner
	const rightInner = (zf: number) => -sideInner(zf)
	const centerX0 = (zf: number) => sideInner(zf) + GAP
	const centerX1 = (zf: number) => -sideInner(zf) - GAP

	// The center column's sloped end face is fixed (the "bar" seen from
	// above); the USB port sits in a tab at its foot.
	root.add(
		new THREE.Mesh(
			part({
				x0: centerX0,
				x1: centerX1,
				z0: BAR_FROM,
				z1: BZ1,
				walls: { x0: { run: 1.5 }, x1: { run: 1.5 }, z0: { run: 1 }, z1: { run: 15, crest: 3 } },
				radii: { x0z0: 1.6, x1z0: 1.6, x1z1: 3, x0z1: 3 },
				// Sits just under the side pedals' end faces so all three line up.
				height: () => 45,
			}),
			shell,
		),
	)
	const tab = new THREE.Mesh(new THREE.BoxGeometry(38, 10, 5), shell)
	tab.position.set(0, 13, zw(BZ1 - 1))
	root.add(tab)

	// Pedals: a hinge group at the low end, the pedal inside it.
	const glowMat = (base: THREE.MeshStandardMaterial) => {
		const m = base.clone()
		m.emissive = new THREE.Color(0x3dff9a)
		m.emissiveIntensity = 0
		return m
	}
	const pads = new Map<Pedal, { hinge: THREE.Group; mat: THREE.MeshStandardMaterial; target: number; t: number }>()
	const pickables: THREE.Object3D[] = []

	function addPad(pedal: Pedal, geom: THREE.BufferGeometry) {
		const mat = glowMat(shell)
		const mesh = new THREE.Mesh(geom, mat)
		mesh.userData.pedal = pedal
		const hinge = new THREE.Group()
		hinge.position.set(0, BODY_Y, zw(HINGE_ZF))
		mesh.position.set(0, -BODY_Y, -zw(HINGE_ZF))
		hinge.add(mesh)
		root.add(hinge)
		pickables.push(mesh)
		pads.set(pedal, { hinge, mat, target: 0, t: 0 })
	}

	// Side pedals: a steep outer wall, a sloped inner wall into the gap, a
	// shallower end wall at the tall end (blending round the big corner), and
	// a rounded nose at the low end.
	const outer: Wall = { run: 9 }
	const inner: Wall = { run: 9, bevel: true }
	const nose: Wall = { run: 13, round: true, foot: 12 }
	const end: Wall = { run: 18, crest: 3 }
	const sideHeight = (zf: number) => ramp(zf) + SIDE_LIFT
	// The model is shown turned 180° (see below), so the pedal built on -X is
	// the one on the viewer's right.
	addPad(
		"right",
		part({
			x0: () => -BW / 2,
			x1: leftInner,
			z0: BZ0,
			z1: BZ1,
			walls: { x0: outer, x1: inner, z0: nose, z1: end },
			radii: { x0z0: 5, x1z0: 4, x1z1: 3, x0z1: 26 },
			height: sideHeight,
		}),
	)
	addPad(
		"left",
		part({
			x0: rightInner,
			x1: () => BW / 2,
			z0: BZ0,
			z1: BZ1,
			walls: { x0: inner, x1: outer, z0: nose, z1: end },
			radii: { x0z0: 4, x1z0: 5, x1z1: 26, x0z1: 3 },
			height: sideHeight,
		}),
	)
	addPad(
		"center",
		part({
			x0: centerX0,
			x1: centerX1,
			z0: BZ0 + 5,
			z1: BAR_FROM - 1,
			walls: { x0: { run: 2.5 }, x1: { run: 2.5 }, z0: { run: 4, round: true, foot: 10 }, z1: { run: 1.5 } },
			radii: { x0z0: 3, x1z0: 3, x1z1: 2, x0z1: 2 },
			height: ramp,
			// A dark slot shows under the center pedal's low end.
			bottom: BODY_Y + 2.5,
		}),
	)

	// A green light that blooms under whatever is pressed.
	const pressLight = new THREE.PointLight(0x3dff9a, 0, 170, 0)
	pressLight.position.set(0, 80, 20)
	scene.add(pressLight)

	// Sizing.
	function resize() {
		const w = host.clientWidth
		const h = Math.round(w * (debug.aspect ?? 0.66))
		renderer.setSize(w, h, false)
		canvas.style.width = `${w}px`
		canvas.style.height = `${h}px`
		camera.aspect = w / h
		camera.updateProjectionMatrix()
		kick()
	}

	// Render only while something is moving.
	let raf = 0
	function kick() {
		if (!raf) raf = requestAnimationFrame(frame)
	}
	function frame() {
		raf = 0
		let moving = false
		let lit = 0
		let litX = 0
		for (const [pedal, s] of pads) {
			const d = s.target - s.t
			if (Math.abs(d) > 0.001) {
				s.t += d * 0.35
				moving = true
			} else s.t = s.target
			s.hinge.rotation.x = s.t * PRESS_ANGLE
			s.mat.emissiveIntensity = s.t * 0.09
			if (s.t > lit) {
				lit = s.t
				litX = pedal === "left" ? -100 : pedal === "right" ? 100 : 0
			}
		}
		pressLight.intensity = lit * 1.2
		pressLight.position.x = litX
		renderer.render(scene, camera)
		if (moving) kick()
	}

	// Picking.
	const ray = new THREE.Raycaster()
	const ndc = new THREE.Vector2()
	function pick(e: PointerEvent): Pedal | undefined {
		const r = canvas.getBoundingClientRect()
		ndc.set(((e.clientX - r.left) / r.width) * 2 - 1, -((e.clientY - r.top) / r.height) * 2 + 1)
		ray.setFromCamera(ndc, camera)
		return ray.intersectObjects(pickables, false)[0]?.object.userData.pedal
	}

	const active = new Map<number, Pedal>()
	canvas.addEventListener("pointerdown", (e) => {
		if (e.button !== 0 || debug.noPick) return
		const pedal = pick(e)
		if (!pedal) return
		e.preventDefault()
		canvas.setPointerCapture?.(e.pointerId)
		active.set(e.pointerId, pedal)
		hooks.down(pedal)
	})
	const release = (e: PointerEvent) => {
		const pedal = active.get(e.pointerId)
		if (!pedal) return
		active.delete(e.pointerId)
		hooks.up(pedal)
	}
	addEventListener("pointerup", release)
	addEventListener("pointercancel", release)
	canvas.addEventListener("contextmenu", (e) => e.preventDefault())

	new ResizeObserver(resize).observe(host)
	resize()
	debug.onReady?.({ THREE, scene, camera, renderer, root, render: kick })

	return {
		setDown(pedal, down) {
			const s = pads.get(pedal)
			if (!s) return
			s.target = down ? 1 : 0
			kick()
		},
		pxPerMm() {
			const a = new THREE.Vector3(-W / 2, 40, 0).project(camera)
			const b = new THREE.Vector3(W / 2, 40, 0).project(camera)
			return (Math.abs(b.x - a.x) / 2) * canvas.clientWidth / W
		},
	}
}
