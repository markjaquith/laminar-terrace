// A Stream Deck Pedal built from primitives, to scale (mm).
// Width 244 (X), depth 175 (Z), height 49 (Y). The front (+Z, toward the
// viewer) is the tall end with the fixed bar; the back is the low rounded
// nose. Pedals hinge near the front, so pressing drops the back.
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
const HINGE_ZF = 150 // pedals pivot near the front
const PRESS_ANGLE = THREE.MathUtils.degToRad(2)

const lerp = (a: number, b: number, t: number) => a + (b - a) * t
/** World Z for a profile coordinate (0 = back, D = front). */
const zw = (zf: number) => zf - D / 2

// Plan view (from the top-down photo): side pedals are ~59 mm wide at the
// front and taper to ~44 mm at the back; the center widens toward the back.
const cornerInset = (zf: number) => {
	const c = D - CORNER_R
	return zf > c ? CORNER_R - Math.sqrt(Math.max(0, CORNER_R ** 2 - (zf - c) ** 2)) : 0
}
const sideInner = (zf: number) => -W / 2 + lerp(44, 59, zf / D)
const edges = {
	left: (zf: number): [number, number] => [-W / 2 + cornerInset(zf), sideInner(zf)],
	center: (zf: number): [number, number] => [sideInner(zf) + GAP, -sideInner(zf) - GAP],
	right: (zf: number): [number, number] => [-sideInner(zf), W / 2 - cornerInset(zf)],
}

/** Side profile height, from the back nose (0) to the front (D). */
function topY(zf: number, lift: number) {
	let y: number
	if (zf < 14) y = 20 + 11 * Math.sqrt(1 - ((14 - zf) / 14) ** 2)
	else if (zf < 148) y = lerp(31, 48.4, (zf - 14) / 134)
	else if (zf < 155) y = 48.4 + 0.8 * Math.sin(((zf - 148) / 7) * Math.PI)
	else y = lerp(48.4, 14, (zf - 155) / (D - 2 - 155))
	return y + lift
}

/** A closed side-profile shape from `start` to `end`, finely sampled. */
function profile(start: number, end: number, lift: number, bottom = PAD_Y): THREE.Shape {
	const s = new THREE.Shape()
	s.moveTo(start, bottom)
	for (let zf = start; zf < end; zf += 1.5) s.lineTo(zf, topY(zf, lift))
	s.lineTo(end, topY(end, lift))
	s.lineTo(end, bottom)
	s.closePath()
	return s
}

/**
 * Extrudes a profile across X, then warps each vertex so the slab follows
 * the plan-view edges at its depth.
 */
function slab(
	shape: THREE.Shape,
	edge: (zf: number) => [number, number],
	opts: { bevel?: number; chamfer?: { side: 0 | 1; mm: number } } = {},
) {
	const bevel = opts.bevel ?? 1.4
	const nominal = 100
	const g = new THREE.ExtrudeGeometry(shape, {
		depth: nominal - 2 * bevel,
		bevelEnabled: true,
		bevelThickness: bevel,
		bevelSize: bevel,
		bevelSegments: 3,
		curveSegments: 4,
	})
	const pos = g.attributes.position
	for (let i = 0; i < pos.count; i++) {
		const zf = pos.getX(i)
		const y = pos.getY(i)
		let u = (pos.getZ(i) + bevel) / nominal
		const [a, b] = edge(zf)
		const width = b - a
		if (opts.chamfer) {
			// Lean the outer wall in toward the top.
			const lean = (opts.chamfer.mm / width) * Math.max(0, (y - BODY_Y - 4) / (H - BODY_Y - 4))
			const fromOuter = opts.chamfer.side === 0 ? u : 1 - u
			const k = Math.max(0, 1 - fromOuter * 6)
			u += (opts.chamfer.side === 0 ? 1 : -1) * k * lean
		}
		pos.setXYZ(i, lerp(a, b, u), y, zw(zf))
	}
	// Mapping profile z to world Z mirrors the mesh; restore outward winding.
	for (let i = 0; i < pos.count; i += 3) {
		for (const attr of Object.values(g.attributes)) {
			const n = attr.itemSize
			for (let k = 0; k < n; k++) {
				const t = attr.array[(i + 1) * n + k]
				attr.array[(i + 1) * n + k] = attr.array[(i + 2) * n + k]
				attr.array[(i + 2) * n + k] = t
			}
		}
	}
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
	root.add(plate(-5, PAD_Y - BODY_Y, BODY_Y, rubber))

	// Fixed bar across the front of the center pedal, with the USB tab.
	root.add(new THREE.Mesh(slab(profile(BAR_FROM, D - 2, 0.4, BODY_Y), edges.center), shell))
	const tab = new THREE.Mesh(new THREE.BoxGeometry(40, 9, 4), shell)
	tab.position.set(0, 15, zw(D - 1))
	root.add(tab)

	// Pedals: a hinge group near the front, the slab inside it.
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
		const hy = topY(HINGE_ZF, 0)
		hinge.position.set(0, hy, zw(HINGE_ZF))
		mesh.position.set(0, -hy, -zw(HINGE_ZF))
		hinge.add(mesh)
		root.add(hinge)
		pickables.push(mesh)
		pads.set(pedal, { hinge, mat, target: 0, t: 0 })
	}

	addPad("left", slab(profile(0, D - 2, 2.5), edges.left, { chamfer: { side: 0, mm: 5 } }))
	addPad("right", slab(profile(0, D - 2, 2.5), edges.right, { chamfer: { side: 1, mm: 5 } }))
	addPad("center", slab(profile(0, BAR_FROM - 1.5, 0), edges.center))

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
			s.hinge.rotation.x = -s.t * PRESS_ANGLE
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
