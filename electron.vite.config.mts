import path from 'node:path';
import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import tailwindcss from '@tailwindcss/vite';

// https://vitejs.dev/config
export default defineConfig({
  plugins: [tailwindcss(), react()],
  build: {
    // Embed the recorded click sounds as data URLs (cursor/audio.ts decodes them
    // with fetch, which can't read file:// in the packaged app or export window).
    assetsInlineLimit: (filePath) =>
      /[\\/]src[\\/]assets[\\/]sounds[\\/]clicks[\\/]/.test(filePath) ? true : undefined,
  },
  resolve: {
    alias: {
      src: path.resolve(__dirname, 'src'),
    },
  },
});
