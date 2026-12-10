import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import path from 'path';
import production from './config/production.json';

const backendUrl = (process.env.BIT_BACKEND_URL || production.backendUrl).replace(/\/+$/, '');

export default defineConfig(() => ({
  define: {
    __PRODUCTION_BACKEND_URL__: JSON.stringify(backendUrl),
  },
  plugins: [
    react(),
    {
      name: 'fingerbox-desktop-config',
      generateBundle() {
        this.emitFile({ type: 'asset', fileName: 'production.json', source: JSON.stringify({ backendUrl }) });
      },
    },
  ],
  base: './',
  root: '.',
  build: {
    outDir: 'dist-renderer',
    emptyOutDir: true,
    minify: 'terser',
    terserOptions: { compress: { passes: 2 } },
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
