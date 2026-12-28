import { defineConfig } from 'vite';

const API = process.env.AUTOGEO_API ?? 'http://127.0.0.1:7878';

export default defineConfig({
  root: 'web',
  clearScreen: false,
  build: { outDir: '../dist', emptyOutDir: true, target: 'es2022', chunkSizeWarningLimit: 2000 },
  server: {
    port: 5173,
    strictPort: true,
    // browser mode: the API runs separately (scripts/server.sh) and is proxied here
    proxy: { '/api': { target: API, changeOrigin: true } },
  },
});
