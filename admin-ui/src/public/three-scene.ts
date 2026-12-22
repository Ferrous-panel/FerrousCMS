import { mountThreeScene, Scene3DHandle, Scene3DPreset } from '../lib/threeEngine';

const VALID_PRESETS = new Set<Scene3DPreset>([
  'metallic_torus',
  'wireframe_terrain',
  'crystal_icosahedron',
  'orbital_rings',
  'floating_cubes',
]);

const activeHandles = new WeakMap<Element, Scene3DHandle>();

function hydrateElement(el: HTMLElement) {
  if (activeHandles.has(el)) return;
  const canvas = el.querySelector<HTMLCanvasElement>('canvas.fc-scene3d-canvas');
  if (!canvas) return;

  const rawPreset = (el.dataset.preset ?? 'metallic_torus') as Scene3DPreset;
  const preset: Scene3DPreset = VALID_PRESETS.has(rawPreset) ? rawPreset : 'metallic_torus';
  const primaryColor = el.dataset.primary ?? '#D94E14';
  const accentColor = el.dataset.accent ?? '#F59E0B';
  const bgColor = el.dataset.bg ?? '#111318';
  const parsedSpeed = Number.parseFloat(el.dataset.speed ?? '0.6');
  const speed = Number.isFinite(parsedSpeed) ? parsedSpeed : 0.6;
  const wireframe = el.dataset.wireframe === '1';
  const interactive = el.dataset.interactive !== '0';

  const handle = mountThreeScene(canvas, {
    preset,
    primaryColor,
    accentColor,
    bgColor,
    speed,
    wireframe,
    interactive,
  });
  activeHandles.set(el, handle);
}

function hydrateAll() {
  const nodes = document.querySelectorAll<HTMLElement>('[data-fc-scene3d="1"]');
  nodes.forEach((node) => hydrateElement(node));
}

if (document.readyState === 'loading') {
  document.addEventListener('DOMContentLoaded', hydrateAll, { once: true });
} else {
  hydrateAll();
}
