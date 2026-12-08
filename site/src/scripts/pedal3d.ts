// A Stream Deck Pedal built from primitives, to scale (mm).
// Width 244 (X), depth 175 (Z, front is +Z), height 49 (Y).
import * as THREE from "three"
import { RoomEnvironment } from "three/examples/jsm/environments/RoomEnvironment.js"

export type Pedal = "left" | "center" | "right"

const W = 244
const D = 175
const SIDE = 46
const GAP = 2
const CENTER = W - 2 * SIDE - 2 * GAP
const BAR = 16 // fixed bar across the front of the center pedal
const BODY_Y = 9 // top of the base plate
const HINGE_Z = D / 2 - 14 // pedals pivot near the front
const PRESS_ANGLE = THREE.MathUtils.degToRad(3)

/** Side profile: z from the front (0) to the back (D), height y. */
function profile(lift = 0, start = 0): THREE.Shape {
	const top = (z: number) => 31 + ((z - 14) * 17.5) / 132 + lift
	const s = new THREE.Shape()
	s.moveTo(start, BODY_Y)
	if (start === 0) {
		s.lineTo(0, 20 + lift)
		s.quadraticCurveTo(0, 30 + lift, 14, top(14))
	} else {
		s.lineTo(start, top(start) - 1.5)
		s.quadraticCurveTo(start, top(start), start + 2, top(start + 2))
	}
	s.lineTo(146, top(146))
	s.quadraticCurveTo(151, 49.2 + lift, 153, 47 + lift)
	s.lineTo(D - 2, 14)
	s.lineTo(D - 2, BODY_Y)
	s.closePath()
	return s
}

/** Extrudes a profile along X and places it with its left edge at x0. */
function slab(shape: THREE.Shape, width: number, x0: number, bevel = 1.6) {
	const g = new THREE.ExtrudeGeometry(shape, {
		depth: width - 2 * bevel,
		bevelEnabled: true,
		bevelThickness: bevel,
		bevelSize: bevel,
		bevelSegments: 3,
		curveSegments: 16,
	})
	// Shape space: (x=z_from_front, y=height), extruded along +Z. Map to
	// world: X = x0 + extrusion, Y = height, Z = D/2 - z_from_front.
	const pos = g.attributes.position
	for (let i = 0; i < pos.count; i++) {
		const zf = pos.getX(i)
		const y = pos.getY(i)
		const e = pos.getZ(i)
		pos.setXYZ(i, x0 + bevel + e, y, D / 2 - zf)
	}
	g.computeVertexNormals()
	return g
}

/** Pulls the outer wall of a side pedal inward toward the top (chamfer). */
function chamfer(g: THREE.BufferGeometry, outerX: number, dir: 1 | -1, amount: number) {
	const pos = g.attributes.position
	for (let i = 0; i < pos.count; i++) {
		const x = pos.getX(i)
		const y = pos.getY(i)
		const near = 1 - Math.min(1, Math.abs(x - outerX) / 8)
		if (near <= 0) continue
		const t = Math.max(0, (y - BODY_Y - 6) / 34)
		pos.setX(i, x + dir * near * amount * t)
	}
	g.computeVertexNormals()
}

function roundedRect(w: number, d: number, r: number) {
	const s = new THREE.Shape()
	const x = -w / 2
	const y = -d / 2
	s.moveTo(x + r, y)
	s.lineTo(x + w - r, y)
	s.quadraticCurveTo(x + w, y, x + w, y + r)
	s.lineTo(x + w, y + d - r)
	s.quadraticCurveTo(x + w, y + d, x + w - r, y + d)
	s.lineTo(x + r, y + d)
	s.quadraticCurveTo(x, y + d, x, y + d - r)
	s.lineTo(x, y + r)
	s.quadraticCurveTo(x, y, x + r, y)
	return s
}

function plate(w: number, d: number, r: number, h: number, y: number, mat: THREE.Material) {
	const g = new THREE.ExtrudeGeometry(roundedRect(w, d, r), {
		depth: h,
		bevelEnabled: false,
		curveSegments: 12,
	})
	g.rotateX(-Math.PI / 2)
	const m = new THREE.Mesh(g, mat)
	m.position.y = y
	return m
}

export interface PedalView {
	setDown(pedal: Pedal, down: boolean): void
	/** Pixels per millimetre at pedal height, for sizing the foot. */
	pxPerMm(): number
}

export function mountPedal(
	host: HTMLElement,
	canvas: HTMLCanvasElement,
	hooks: { down(p: Pedal): void; up(p: Pedal): void },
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
	camera.position.set(120, 290, 370)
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
		[-95, -65],
		[95, -65],
		[-95, 65],
		[95, 65],
	]) {
		const foot = new THREE.Mesh(new THREE.CylinderGeometry(9, 9, 5, 20), rubber)
		foot.position.set(x, 2.5, z)
		root.add(foot)
	}
	root.add(plate(W + 4, D + 4, 18, 3, 5, dark))
	root.add(plate(W - 6, D - 6, 14, 2, 8, rubber))

	// Fixed bar across the front of the center pedal.
	const barShape = new THREE.Shape()
	barShape.moveTo(0, BODY_Y)
	barShape.lineTo(0, 19)
	barShape.quadraticCurveTo(0, 28.5, 10, 29)
	barShape.lineTo(BAR, 29.6)
	barShape.lineTo(BAR, BODY_Y)
	barShape.closePath()
	root.add(new THREE.Mesh(slab(barShape, CENTER, -CENTER / 2, 1.2), shell))

	// Pedals: a hinge group at the front, the slab inside it.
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
		hinge.position.set(0, BODY_Y, HINGE_Z)
		mesh.position.set(0, -BODY_Y, -HINGE_Z)
		hinge.add(mesh)
		root.add(hinge)
		pickables.push(mesh)
		pads.set(pedal, { hinge, mat, target: 0, t: 0 })
	}

	const left = slab(profile(2.5), SIDE, -W / 2)
	chamfer(left, -W / 2, 1, 9)
	addPad("left", left)
	const right = slab(profile(2.5), SIDE, W / 2 - SIDE)
	chamfer(right, W / 2, -1, 9)
	addPad("right", right)

	// The center plate starts behind the fixed bar.
	addPad("center", slab(profile(0, BAR + 1.5), CENTER, -CENTER / 2))

	// A green light that blooms under whatever is pressed.
	const pressLight = new THREE.PointLight(0x3dff9a, 0, 170, 0)
	pressLight.position.set(0, 80, 20)
	scene.add(pressLight)

	// Sizing and parallax.
	let tiltX = 0
	let tiltY = 0
	let tiltTX = 0
	let tiltTY = 0
	function resize() {
		const w = host.clientWidth
		const h = Math.round(w * 0.66)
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
		const dx = tiltTX - tiltX
		const dy = tiltTY - tiltY
		if (Math.abs(dx) + Math.abs(dy) > 0.0001) {
			tiltX += dx * 0.12
			tiltY += dy * 0.12
			moving = true
		}
		root.rotation.y = tiltX
		root.rotation.x = tiltY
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
		if (e.button !== 0) return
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
	canvas.addEventListener("pointermove", (e) => {
		const r = canvas.getBoundingClientRect()
		tiltTX = ((e.clientX - r.left) / r.width - 0.5) * 0.12
		tiltTY = ((e.clientY - r.top) / r.height - 0.5) * 0.06
		canvas.dataset.over = pick(e) ? "pedal" : ""
		kick()
	})
	canvas.addEventListener("pointerleave", () => {
		tiltTX = 0
		tiltTY = 0
		kick()
	})
	canvas.addEventListener("contextmenu", (e) => e.preventDefault())

	new ResizeObserver(resize).observe(host)
	resize()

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
