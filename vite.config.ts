import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

// Tauri ожидает фиксированный порт 1420 и не должен перезагружаться от изменений в src-tauri.
export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: {
      ignored: ['**/src-tauri/**', '**/target/**', '**/crates/**'],
    },
  },
  build: {
    target: 'esnext',
    outDir: 'dist',
    emptyOutDir: true,
  },
});
