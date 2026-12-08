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
const GAP = 2
const BODY_Y = 9 // top of the base plate
const PAD_Y = 15 // underside of the pedals, above a fixed inner body
// Profile coordinate `zf` runs from the back nose (0) to the front (D).
const CORNER_R = 25 // plan-view radius of the two front outer corners
const BAR_FROM = 157 // fixed bar across the front of the center pedal
const HINGE_ZF = 8 // pedals pivot at the low rounded end; the bar end drops
const PRESS_ANGLE = THREE.MathUtils.degToRad(2)

const lerp = (a: number, b: number, t: number) => a + (b - a) * t
/** World Z for a profile coordinate (0 = back, D = front). */
const zw = (zf: number) => zf - D / 2

// Plan view (from the top-down photo): side pedals are ~61 mm wide at the
// front and taper to ~47 mm at the back; the center widens toward the back.
const cornerInset = (zf: number) => {
	const c = D - CORNER_R
	return zf > c ? CORNER_R - Math.sqrt(Math.max(0, CORNER_R ** 2 - (zf - c) ** 2)) : 0
}
const sideInner = (zf: number) => -W / 2 + lerp(47, 61, zf / D)
const edges = {
	left: (zf: number): [number, number] => [-W / 2 + cornerInset(zf), sideInner(zf)],
	center: (zf: number): [number, number] => [sideInner(zf) + GAP, -sideInner(zf) - GAP],
	right: (zf: number): [number, number] => [-sideInner(zf), W / 2 - cornerInset(zf)],
}

// Side profile key points at the tall end: the top ramp ends at RAMP_END,
// a narrow chamfer runs to CHAMFER_END, then the steep end face drops.
const RAMP_END = 149
const CHAMFER_END = 154
/** Profile positions where the surface should crease rather than blend. */
const CREASES = [RAMP_END, CHAMFER_END]

/** Side profile height, from the low rounded end (0) to the tall end (D). */
function topY(zf: number, lift: number) {
	let y: number
	// The rounded end curves all the way down to the pedal's underside, so
	// the edge chamfers wrap over it and run down the end face.
	if (zf < 14) {
		const k = Math.sqrt(Math.max(0, 1 - ((14 - zf) / 14) ** 2))
		return PAD_Y + (31 + lift - PAD_Y) * k
	} else if (zf < RAMP_END) y = lerp(31, 48.6, (zf - 14) / (RAMP_END - 14))
	else if (zf < CHAMFER_END) y = lerp(48.6, 45.6, (zf - RAMP_END) / (CHAMFER_END - RAMP_END))
	else y = lerp(45.6, 14, (zf - CHAMFER_END) / (D - 2 - CHAMFER_END))
	return y + lift
}

/** Edge bevel: size across, size down, and segments (1 = flat, more = rounded). */
type Chamfer = [horizontal: number, vertical: number, segments?: number]

/**
 * Sweeps a chamfered cross-section along the depth of a pedal. At each
 * profile position the section spans the plan edges, rises to the profile
 * height, and bevels its two top edges.
 */
function loft(
	edge: (zf: number) => [number, number],
	o: {
		start: number
		end: number
		lift?: number
		bottom?: number
		left?: Chamfer
		right?: Chamfer
	},
) {
	const bottom = o.bottom ?? PAD_Y
	const left = o.left ?? [1.5, 1.5]
	const right = o.right ?? [1.5, 1.5]
	// Sample along the depth, splitting into separate runs at creases so
	// normals don't blend across them.
	const cuts = [o.start, ...CREASES.filter((c) => c > o.start && c < o.end), o.end]
	const runs: number[][] = []
	for (let c = 0; c < cuts.length - 1; c++) {
		const run: number[] = []
		for (let zf = cuts[c]; zf < cuts[c + 1]; zf += zf < 14 ? Math.max(0.15, zf * 0.35) : 1.5) run.push(zf)
		run.push(cuts[c + 1])
		runs.push(run)
	}

	// Cross-section, counter-clockwise seen from the front: bottom-left,
	// bottom-right, up the right wall, over the right bevel, across the top,
	// down the left bevel.
	const ring = (zf: number): THREE.Vector3[] => {
		const [a, b] = edge(zf)
		// At the tall end the profile drops below the underside; keep a lip.
		const top = zf > D / 2 ? Math.max(bottom + 3, topY(zf, o.lift ?? 0)) : topY(zf, o.lift ?? 0)
		const room = (top - bottom) * 0.6
		const z = zw(zf)
		const pts = [new THREE.Vector3(a, bottom, z), new THREE.Vector3(b, bottom, z)]
		const [rh, rv, rn = 1] = right
		for (let i = 0; i <= rn; i++) {
			const t = (i / rn) * (Math.PI / 2)
			pts.push(new THREE.Vector3(b - rh * (1 - Math.cos(t)), top - Math.min(rv, room) * (1 - Math.sin(t)), z))
		}
		const [lh, lv, ln = 1] = left
		for (let i = 0; i <= ln; i++) {
			const t = (i / ln) * (Math.PI / 2)
			pts.push(new THREE.Vector3(a + lh * (1 - Math.sin(t)), top - Math.min(lv, room) * (1 - Math.cos(t)), z))
		}
		return pts
	}
	const pos: number[] = []
	const idx: number[] = []
	const all = runs.map((run) => run.map(ring))
	const rings = all.flat()
	const n = rings[0].length
	// Each side of the section, in each run, is its own strip: creases stay
	// sharp while each face shades smoothly along the depth.
	for (const runRings of all) {
		for (let k = 0; k < n; k++) {
			const base = pos.length / 3
			for (const r of runRings) {
				const p = r[k]
				const q = r[(k + 1) % n]
				pos.push(p.x, p.y, p.z, q.x, q.y, q.z)
			}
			for (let i = 0; i < runRings.length - 1; i++) {
				const p0 = base + i * 2
				const q0 = p0 + 1
				const p1 = p0 + 2
				const q1 = p0 + 3
				idx.push(p0, q0, q1, p0, q1, p1)
			}
		}
	}
	// End caps (convex, so a fan works).
	for (const [r, flip] of [
		[rings[rings.length - 1], false],
		[rings[0], true],
	] as const) {
		const base = pos.length / 3
		for (const p of r) pos.push(p.x, p.y, p.z)
		for (let k = 1; k < n - 1; k++)
			flip ? idx.push(base, base + k + 1, base + k) : idx.push(base, base + k, base + k + 1)
	}
	const g = new THREE.BufferGeometry()
	g.setAttribute("position", new THREE.Float32BufferAttribute(pos, 3))
	g.setIndex(idx)
	g.computeVertexNormals()
	return g
}

/** Plan outline: big rounded front corners, small back corners. */
function footprint(inflate: number) {
	const s = new THREE.Shape()
	const x0 = -W / 2 - inflate
	const x1 = W / 2 + inflate
	const zFront = D / 2 + inflate
	const zBack = -D / 2 - inflate
	const rf = CORNER_R + inflate
	const rb = 6 + inflate
	// Shape XY is plan X / -Z (so +Y is the back); rotated into place after.
	s.moveTo(x0 + rf, -zFront)
	s.lineTo(x1 - rf, -zFront)
	s.absarc(x1 - rf, -zFront + rf, rf, -Math.PI / 2, 0, false)
	s.lineTo(x1, -zBack - rb)
	s.quadraticCurveTo(x1, -zBack, x1 - rb, -zBack)
	s.lineTo(x0 + rb, -zBack)
	s.quadraticCurveTo(x0, -zBack, x0, -zBack - rb)
	s.lineTo(x0, -zFront + rf)
	s.absarc(x0 + rf, -zFront + rf, rf, Math.PI, Math.PI * 1.5, false)
	return s
}

function plate(inflate: number, h: number, y: number, mat: THREE.Material) {
	const g = new THREE.ExtrudeGeometry(footprint(inflate), {
		depth: h,
		bevelEnabled: false,
		curveSegments: 16,
	})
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

	// Base: rubber feet, flange plate, recessed body.
	for (const [x, z] of [
		[-95, -62],
		[95, -62],
		[-95, 62],
		[95, 62],
	]) {
		const foot = new THREE.Mesh(new THREE.CylinderGeometry(9, 9, 5, 20), rubber)
		foot.position.set(x, 2.5, z)
		root.add(foot)
	}
	root.add(plate(2, 3, 5, dark))
	root.add(plate(-3, 2, 8, rubber))
	root.add(plate(-5, PAD_Y - BODY_Y - 2, BODY_Y, rubber))

	// Fixed bar across the front of the center pedal, with the USB tab.
	root.add(
		new THREE.Mesh(
			loft(edges.center, { start: BAR_FROM, end: D - 2, lift: 0.4, bottom: BODY_Y, left: [2, 2], right: [2, 2] }),
			shell,
		),
	)
	const tab = new THREE.Mesh(new THREE.BoxGeometry(38, 9, 4), shell)
	tab.position.set(0, 15, zw(D - 1))
	root.add(tab)

	// Pedals: a hinge group at the nose, the slab inside it.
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
		const hy = PAD_Y
		hinge.position.set(0, hy, zw(HINGE_ZF))
		mesh.position.set(0, -hy, -zw(HINGE_ZF))
		hinge.add(mesh)
		root.add(hinge)
		pickables.push(mesh)
		pads.set(pedal, { hinge, mat, target: 0, t: 0 })
	}

	// Side pedals: flat chamfers on both long edges, wider on the outside.
	const outer: Chamfer = [10, 11]
	const inner: Chamfer = [6, 5]
	// The model is shown turned 180° (see below), so the pedal built on +X is
	// the one on the viewer's left.
	addPad("right", loft(edges.left, { start: 0, end: D - 2, lift: 2.5, left: outer, right: inner }))
	addPad("left", loft(edges.right, { start: 0, end: D - 2, lift: 2.5, left: inner, right: outer }))
	addPad("center", loft(edges.center, { start: 0, end: BAR_FROM - 1.5, left: [2, 2], right: [2, 2] }))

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
