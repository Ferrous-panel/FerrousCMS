import { defineConfig } from 'vite';
import { resolve } from 'node:path';

/**
 * Builds the standalone, strict-CSP-compliant public Three.js scene runtime
 * into `dist/three-scene.js` so Rust (`rust-embed`) serves it at `/static/three-scene.js`
 * with zero external CDN dependencies.
 */
export default defineConfig({
  build: {
    outDir: 'dist',
    emptyOutDir: false,
    sourcemap: false,
    lib: {
      entry: resolve(__dirname, 'src/public/three-scene.ts'),
      name: 'FerrousScene3D',
      formats: ['iife'],
      fileName: () => 'three-scene.js',
    },
    rollupOptions: {
      output: {
        inlineDynamicImports: true,
      },
    },
  },
});
