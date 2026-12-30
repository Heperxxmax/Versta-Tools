import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

// The Tauri shell loads this dev server in development and dist-ui when packaged.
export default defineConfig({
  clearScreen: false,
  server: {
    port: 5173,
    strictPort: true,
    // Rust build output changes constantly and is locked while it runs.
    watch: { ignored: ['**/src-tauri/**', '**/release*/**'] },
  },
  build: {
    outDir: 'dist-ui',
    target: 'es2022',
  },
  plugins: [react()],
});
