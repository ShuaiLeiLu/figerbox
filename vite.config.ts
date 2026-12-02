import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import path from 'path';
import production from './config/production.json';

export default defineConfig(({ mode }) => ({
  define: {
    __PRODUCTION_BACKEND_URL__: JSON.stringify(mode === 'release' ? production.backendUrl : ''),
  },
  plugins: [react()],
  base: './',
  root: '.',
  build: {
    outDir: 'dist-renderer',
    emptyOutDir: true,
  },
  resolve: {
    alias: {
      '@': path.resolve(__dirname, 'src'),
    },
  },
  server: {
    port: 5173,
    strictPort: true,
  },
}));
