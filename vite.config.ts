import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import path from 'path';
import production from './config/production.json';

const backendUrl = (process.env.BIT_BACKEND_URL || production.backendUrl).replace(/\/+$/, '');
const prodCfg = production as Record<string, string | undefined>;
const updateManifestUrl = (process.env.FINGERBOX_UPDATE_MANIFEST_URL || prodCfg.updateManifestUrl || '').trim();
const updatePublicKey = (process.env.FINGERBOX_UPDATE_PUBLIC_KEY || prodCfg.updatePublicKey || '').trim();
const updateChannel = (process.env.FINGERBOX_UPDATE_CHANNEL || prodCfg.updateChannel || '').trim();
const emittedProduction: Record<string, string> = { backendUrl };
if (updateManifestUrl) emittedProduction.updateManifestUrl = updateManifestUrl;
if (updatePublicKey) emittedProduction.updatePublicKey = updatePublicKey;
if (updateChannel) emittedProduction.updateChannel = updateChannel;

export default defineConfig(() => ({
  define: {
    __PRODUCTION_BACKEND_URL__: JSON.stringify(backendUrl),
  },
  plugins: [
    react(),
    {
      name: 'fingerbox-desktop-config',
      generateBundle() {
        this.emitFile({ type: 'asset', fileName: 'production.json', source: JSON.stringify(emittedProduction) });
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
