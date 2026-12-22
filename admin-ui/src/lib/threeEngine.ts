import {
  ACESFilmicToneMapping,
  AmbientLight,
  BoxGeometry,
  BufferGeometry,
  Color,
  DirectionalLight,
  DoubleSide,
  EdgesGeometry,
  Float32BufferAttribute,
  Group,
  IcosahedronGeometry,
  LineBasicMaterial,
  LineSegments,
  Mesh,
  MeshStandardMaterial,
  Object3D,
  PerspectiveCamera,
  PlaneGeometry,
  PointLight,
  Points,
  PointsMaterial,
  Scene,
  SRGBColorSpace,
  TorusGeometry,
  TorusKnotGeometry,
  WebGLRenderer,
} from 'three';

export type Scene3DPreset =
  | 'metallic_torus'
  | 'wireframe_terrain'
  | 'crystal_icosahedron'
  | 'orbital_rings'
  | 'floating_cubes';

export interface Scene3DOptions {
  preset: Scene3DPreset;
  primaryColor: string;
  accentColor: string;
  bgColor: string;
  speed: number;
  wireframe: boolean;
  interactive: boolean;
}

export interface Scene3DHandle {
  destroy: () => void;
}

export const SCENE_3D_PRESETS: {
  id: Scene3DPreset;
  labelVi: string;
  labelEn: string;
  descVi: string;
  descEn: string;
}[] = [
  {
    id: 'metallic_torus',
    labelVi: 'Khối xoắn Kim loại (Forged Knot)',
    labelEn: 'Forged Metallic Knot',
    descVi: 'Điêu khắc kim loại rèn ánh đồng với các hạt phôi nổi.',
    descEn: 'Brushed forged-copper torus knot with ambient metallic embers.',
  },
  {
    id: 'wireframe_terrain',
    labelVi: 'Địa hình Sóng lưới (Terrain)',
    labelEn: 'Topographic Wave Terrain',
    descVi: 'Mặt phẳng địa hình 3D gợn sóng động dạng wireframe kiến trúc.',
    descEn: 'Dynamic architectural topographic wave mesh with dual strata.',
  },
  {
    id: 'crystal_icosahedron',
    labelVi: 'Tinh thể Đa diện (Crystal Core)',
    labelEn: 'Faceted Crystal Core',
    descVi: 'Lõi đa diện ánh kim nằm trong khung lồng hình học xoay ngược chiều.',
    descEn: 'Faceted metallic core suspended inside a counter-rotating wireframe cage.',
  },
  {
    id: 'orbital_rings',
    labelVi: 'Vòng quỹ đạo (Gyroscope Rings)',
    labelEn: 'Gyroscope Orbital Rings',
    descVi: 'Ba vòng quỹ đạo đồng tâm quay điều hòa quanh tâm lõi.',
    descEn: 'Three interlocking precision rings orbiting a forged core.',
  },
  {
    id: 'floating_cubes',
    labelVi: 'Khối kiến trúc Mô-đun (Lattice)',
    labelEn: 'Modular Block Lattice',
    descVi: 'Ma trận 27 khối lập phương chuyển động nhịp nhàng, biểu trưng cho CMS block.',
    descEn: '27-block architectural lattice pulsing gently to evoke modular blocks.',
  },
];

function safeHex(input: string | undefined, fallback: string): string {
  if (!input) return fallback;
  const trimmed = input.trim();
  return /^#([0-9a-fA-F]{3}|[0-9a-fA-F]{6})$/.test(trimmed) ? trimmed : fallback;
}

function createStarfield(colorHex: string, count = 90): Points {
  const positions = new Float32Array(count * 3);
  for (let i = 0; i < count; i += 1) {
    // Deterministic-ish golden spiral distribution for pleasing balance
    const phi = Math.acos(1 - (2 * (i + 0.5)) / count);
    const theta = Math.PI * (1 + Math.sqrt(5)) * i;
    const radius = 3.2 + (i % 5) * 0.42;
    positions[i * 3] = radius * Math.sin(phi) * Math.cos(theta);
    positions[i * 3 + 1] = radius * Math.cos(phi) * 0.8;
    positions[i * 3 + 2] = radius * Math.sin(phi) * Math.sin(theta);
  }
  const geom = new BufferGeometry();
  geom.setAttribute('position', new Float32BufferAttribute(positions, 3));
  const mat = new PointsMaterial({
    color: new Color(colorHex),
    size: 0.045,
    transparent: true,
    opacity: 0.55,
  });
  return new Points(geom, mat);
}

interface BuiltRig {
  root: Group;
  update: (t: number) => void;
}

function buildPresetRig(opts: Scene3DOptions): BuiltRig {
  const root = new Group();
  const primary = new Color(safeHex(opts.primaryColor, '#D94E14'));
  const accent = new Color(safeHex(opts.accentColor, '#F59E0B'));

  if (opts.preset === 'wireframe_terrain') {
    const planeGeo = new PlaneGeometry(9.5, 9.5, 34, 34);
    const basePos = Float32Array.from(planeGeo.attributes.position.array as Float32Array);
    const matSolid = new MeshStandardMaterial({
      color: primary,
      metalness: 0.45,
      roughness: 0.55,
      wireframe: opts.wireframe,
      side: DoubleSide,
      flatShading: true,
    });
    const terrain = new Mesh(planeGeo, matSolid);
    terrain.rotation.x = -Math.PI * 0.36;
    terrain.position.y = -0.35;
    root.add(terrain);

    if (!opts.wireframe) {
      const wireMat = new MeshStandardMaterial({
        color: accent,
        wireframe: true,
        transparent: true,
        opacity: 0.32,
      });
      const overlay = new Mesh(planeGeo, wireMat);
      overlay.rotation.x = -Math.PI * 0.36;
      overlay.position.y = -0.32;
      root.add(overlay);
    }

    const stars = createStarfield(opts.accentColor, 65);
    root.add(stars);

    return {
      root,
      update: (t: number) => {
        const attr = planeGeo.attributes.position;
        for (let i = 0; i < attr.count; i += 1) {
          const bx = basePos[i * 3] ?? 0;
          const by = basePos[i * 3 + 1] ?? 0;
          const wave =
            Math.sin(bx * 0.85 + t * 1.15) * 0.42 +
            Math.cos(by * 0.75 + t * 0.85) * 0.35 +
            Math.sin((bx + by) * 0.45 - t * 0.6) * 0.2;
          attr.setZ(i, wave);
        }
        attr.needsUpdate = true;
        planeGeo.computeVertexNormals();
        stars.rotation.y = t * 0.08;
      },
    };
  }

  if (opts.preset === 'crystal_icosahedron') {
    const innerGeo = new IcosahedronGeometry(1.18, 0);
    const innerMat = new MeshStandardMaterial({
      color: primary,
      metalness: 0.72,
      roughness: 0.22,
      flatShading: true,
      wireframe: opts.wireframe,
    });
    const inner = new Mesh(innerGeo, innerMat);
    root.add(inner);

    const outerGeo = new IcosahedronGeometry(1.78, 1);
    const edges = new EdgesGeometry(outerGeo);
    const lineMat = new LineBasicMaterial({
      color: accent,
      transparent: true,
      opacity: 0.52,
    });
    const cage = new LineSegments(edges, lineMat);
    root.add(cage);
    outerGeo.dispose();

    const ringGeo = new TorusGeometry(2.25, 0.02, 12, 96);
    const ringMat = new MeshStandardMaterial({
      color: accent,
      metalness: 0.85,
      roughness: 0.25,
    });
    const ring = new Mesh(ringGeo, ringMat);
    ring.rotation.x = Math.PI * 0.38;
    root.add(ring);

    const stars = createStarfield(opts.accentColor, 80);
    root.add(stars);

    return {
      root,
      update: (t: number) => {
        inner.rotation.y = t * 0.55;
        inner.rotation.x = t * 0.28;
        cage.rotation.y = -t * 0.32;
        cage.rotation.z = t * 0.2;
        ring.rotation.z = t * 0.35;
        stars.rotation.y = t * 0.06;
      },
    };
  }

  if (opts.preset === 'orbital_rings') {
    const coreGeo = new IcosahedronGeometry(0.74, 2);
    const coreMat = new MeshStandardMaterial({
      color: primary,
      metalness: 0.78,
      roughness: 0.24,
      wireframe: opts.wireframe,
    });
    const core = new Mesh(coreGeo, coreMat);
    root.add(core);

    const ringSpecs = [
      { r: 1.32, tube: 0.065, color: accent, tiltX: 0.9, tiltY: 0.2 },
      { r: 1.72, tube: 0.05, color: primary, tiltX: 1.4, tiltY: 1.1 },
      { r: 2.1, tube: 0.035, color: accent, tiltX: 0.5, tiltY: 2.1 },
    ];
    const rings: Mesh[] = ringSpecs.map((spec) => {
      const geo = new TorusGeometry(spec.r, spec.tube, 20, 96);
      const mat = new MeshStandardMaterial({
        color: spec.color,
        metalness: 0.82,
        roughness: 0.22,
        wireframe: opts.wireframe,
      });
      const m = new Mesh(geo, mat);
      m.rotation.set(spec.tiltX, spec.tiltY, 0);
      root.add(m);
      return m;
    });

    const stars = createStarfield(opts.accentColor, 75);
    root.add(stars);

    return {
      root,
      update: (t: number) => {
        core.rotation.y = t * 0.4;
        if (rings[0]) {
          rings[0].rotation.x = 0.9 + t * 0.55;
          rings[0].rotation.y = 0.2 + t * 0.35;
        }
        if (rings[1]) {
          rings[1].rotation.y = 1.1 - t * 0.42;
          rings[1].rotation.z = t * 0.3;
        }
        if (rings[2]) {
          rings[2].rotation.x = 0.5 - t * 0.26;
          rings[2].rotation.z = -t * 0.38;
        }
        stars.rotation.y = t * 0.05;
      },
    };
  }

  if (opts.preset === 'floating_cubes') {
    const boxGeo = new BoxGeometry(0.42, 0.42, 0.42);
    const matPrimary = new MeshStandardMaterial({
      color: primary,
      metalness: 0.62,
      roughness: 0.3,
      wireframe: opts.wireframe,
    });
    const matAccent = new MeshStandardMaterial({
      color: accent,
      metalness: 0.72,
      roughness: 0.25,
      wireframe: opts.wireframe,
    });
    const cubes: { mesh: Mesh; bx: number; by: number; bz: number; phase: number }[] = [];
    const spacing = 0.76;
    let idx = 0;
    for (let x = -1; x <= 1; x += 1) {
      for (let y = -1; y <= 1; y += 1) {
        for (let z = -1; z <= 1; z += 1) {
          const isAccent = (x + y + z) % 2 === 0;
          const mesh = new Mesh(boxGeo, isAccent ? matAccent : matPrimary);
          const bx = x * spacing;
          const by = y * spacing;
          const bz = z * spacing;
          mesh.position.set(bx, by, bz);
          root.add(mesh);
          cubes.push({ mesh, bx, by, bz, phase: idx * 0.42 });
          idx += 1;
        }
      }
    }

    const stars = createStarfield(opts.accentColor, 60);
    root.add(stars);

    return {
      root,
      update: (t: number) => {
        root.rotation.y = t * 0.28;
        root.rotation.x = Math.sin(t * 0.25) * 0.22;
        for (const c of cubes) {
          const pulse = 1 + Math.sin(t * 1.4 + c.phase) * 0.14;
          c.mesh.position.set(c.bx * pulse, c.by * pulse, c.bz * pulse);
          c.mesh.rotation.x = t * 0.35 + c.phase * 0.2;
          c.mesh.rotation.y = t * 0.28 + c.phase * 0.3;
        }
        stars.rotation.y = -t * 0.05;
      },
    };
  }

  // Default: metallic_torus — Forged Copper Torus Knot + halo ring + ember particles
  const knotGeo = new TorusKnotGeometry(1.12, 0.34, 148, 28, 2, 3);
  const knotMat = new MeshStandardMaterial({
    color: primary,
    metalness: 0.82,
    roughness: 0.24,
    wireframe: opts.wireframe,
  });
  const knot = new Mesh(knotGeo, knotMat);
  root.add(knot);

  const haloGeo = new TorusGeometry(2.05, 0.022, 16, 110);
  const haloMat = new MeshStandardMaterial({
    color: accent,
    metalness: 0.9,
    roughness: 0.2,
  });
  const halo = new Mesh(haloGeo, haloMat);
  halo.rotation.x = Math.PI * 0.42;
  halo.rotation.y = 0.25;
  root.add(halo);

  const stars = createStarfield(opts.accentColor, 95);
  root.add(stars);

  return {
    root,
    update: (t: number) => {
      knot.rotation.y = t * 0.45;
      knot.rotation.x = t * 0.22;
      halo.rotation.z = -t * 0.28;
      halo.rotation.x = Math.PI * 0.42 + Math.sin(t * 0.5) * 0.12;
      stars.rotation.y = t * 0.06;
    },
  };
}

function disposeObjectTree(obj: Object3D) {
  obj.traverse((node) => {
    const maybeMesh = node as Mesh | LineSegments | Points;
    if (maybeMesh.geometry && typeof maybeMesh.geometry.dispose === 'function') {
      maybeMesh.geometry.dispose();
    }
    const mat = maybeMesh.material;
    if (Array.isArray(mat)) {
      for (const m of mat) {
        if (m && typeof m.dispose === 'function') m.dispose();
      }
    } else if (mat && typeof mat.dispose === 'function') {
      mat.dispose();
    }
  });
}

/**
 * Mounts a Three.js WebGL scene onto a `<canvas>` element with full lifecycle management,
 * pointer-drag orbit interaction, IntersectionObserver auto-pause, ResizeObserver, and GPU disposal.
 */
export function mountThreeScene(
  canvas: HTMLCanvasElement,
  options: Scene3DOptions,
): Scene3DHandle {
  const container = canvas.parentElement;
  if (!container) {
    return { destroy: () => {} };
  }

  let renderer: WebGLRenderer;
  try {
    renderer = new WebGLRenderer({
      canvas,
      antialias: true,
      alpha: false,
      powerPreference: 'high-performance',
    });
  } catch {
    // Graceful degradation if WebGL is unavailable (headless CI / legacy GPU)
    return { destroy: () => {} };
  }

  const bgHex = safeHex(options.bgColor, '#111318');
  const scene = new Scene();
  scene.background = new Color(bgHex);

  const camera = new PerspectiveCamera(42, 1, 0.1, 100);
  camera.position.set(0, 0.2, 5.2);

  renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
  renderer.toneMapping = ACESFilmicToneMapping;
  renderer.toneMappingExposure = 1.12;
  renderer.outputColorSpace = SRGBColorSpace;

  // Studio 3-point lighting: neutral warm ambient + forged key + cool slate rim
  const ambient = new AmbientLight(0xfff4eb, 0.55);
  scene.add(ambient);

  const keyLight = new DirectionalLight(0xfff1e0, 2.3);
  keyLight.position.set(4.5, 5.5, 5.0);
  scene.add(keyLight);

  const rimLight = new PointLight(new Color(safeHex(options.accentColor, '#F59E0B')), 16, 18);
  rimLight.position.set(-4.2, -2.2, 3.6);
  scene.add(rimLight);

  const backLight = new DirectionalLight(0x94a3b8, 1.15);
  backLight.position.set(-3.5, 3.0, -4.5);
  scene.add(backLight);

  const rig = buildPresetRig(options);
  scene.add(rig.root);

  const resize = () => {
    const w = Math.max(container.clientWidth, 1);
    const h = Math.max(container.clientHeight, 1);
    camera.aspect = w / h;
    camera.updateProjectionMatrix();
    renderer.setSize(w, h, false);
  };
  resize();

  const ro = typeof ResizeObserver !== 'undefined' ? new ResizeObserver(resize) : null;
  ro?.observe(container);

  // Pointer drag orbit with smooth inertia
  let dragging = false;
  let lastX = 0;
  let lastY = 0;
  let targetRotY = 0;
  let targetRotX = 0;
  let currentRotY = 0;
  let currentRotX = 0;

  const onPointerDown = (e: PointerEvent) => {
    if (!options.interactive) return;
    dragging = true;
    lastX = e.clientX;
    lastY = e.clientY;
    canvas.style.cursor = 'grabbing';
    try {
      canvas.setPointerCapture(e.pointerId);
    } catch {
      // ignore synthetic events
    }
  };

  const onPointerMove = (e: PointerEvent) => {
    if (!options.interactive || !dragging) return;
    const dx = e.clientX - lastX;
    const dy = e.clientY - lastY;
    lastX = e.clientX;
    lastY = e.clientY;
    targetRotY += dx * 0.0085;
    targetRotX = Math.max(-1.1, Math.min(1.1, targetRotX + dy * 0.0065));
  };

  const onPointerUp = (e: PointerEvent) => {
    if (!dragging) return;
    dragging = false;
    canvas.style.cursor = options.interactive ? 'grab' : 'default';
    try {
      canvas.releasePointerCapture(e.pointerId);
    } catch {
      // ignore
    }
  };

  if (options.interactive) {
    canvas.style.cursor = 'grab';
    canvas.addEventListener('pointerdown', onPointerDown);
    canvas.addEventListener('pointermove', onPointerMove);
    canvas.addEventListener('pointerup', onPointerUp);
    canvas.addEventListener('pointercancel', onPointerUp);
  }

  let isVisible = true;
  const io =
    typeof IntersectionObserver !== 'undefined'
      ? new IntersectionObserver(
          (entries) => {
            isVisible = entries.some((ent) => ent.isIntersecting);
          },
          { threshold: 0.05 },
        )
      : null;
  io?.observe(container);

  const reducedMotion =
    typeof window !== 'undefined' &&
    typeof window.matchMedia === 'function' &&
    window.matchMedia('(prefers-reduced-motion: reduce)').matches;

  let rafId = 0;
  let disposed = false;
  let elapsed = 0;
  let prevTime = performance.now();

  const renderFrame = (now: number) => {
    if (disposed) return;
    rafId = requestAnimationFrame(renderFrame);
    if (!isVisible && !dragging) {
      prevTime = now;
      return;
    }
    const dt = Math.min((now - prevTime) / 1000, 0.08);
    prevTime = now;

    if (!reducedMotion) {
      elapsed += dt * Math.max(0, Math.min(3, options.speed));
    }

    rig.update(elapsed);
    currentRotY += (targetRotY - currentRotY) * 0.1;
    currentRotX += (targetRotX - currentRotX) * 0.1;
    rig.root.rotation.y += currentRotY * 0.04;
    rig.root.rotation.x = currentRotX;

    renderer.render(scene, camera);
  };

  // Render first frame immediately
  rig.update(0);
  renderer.render(scene, camera);
  rafId = requestAnimationFrame(renderFrame);

  return {
    destroy: () => {
      disposed = true;
      cancelAnimationFrame(rafId);
      ro?.disconnect();
      io?.disconnect();
      if (options.interactive) {
        canvas.removeEventListener('pointerdown', onPointerDown);
        canvas.removeEventListener('pointermove', onPointerMove);
        canvas.removeEventListener('pointerup', onPointerUp);
        canvas.removeEventListener('pointercancel', onPointerUp);
      }
      disposeObjectTree(scene);
      renderer.dispose();
    },
  };
}
