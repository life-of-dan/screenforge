import path from 'node:path';
import { defineConfig, type Plugin } from 'vite';
import react from '@vitejs/plugin-react';
import tailwindcss from '@tailwindcss/vite';

/** `window.screenforge` is there before the pages' own code runs. */
const bridgeFirst: Plugin = {
  name: 'screenforge-bridge-first',
  transformIndexHtml: {
    order: 'pre',
    handler: (html) =>
      html.replace(
        '<script type="module"',
        '<script type="module" src="/crates/app/bridge/main.ts"></script>\n    <script type="module"',
      ),
  },
};

const pixi = path.resolve(__dirname, 'crates/app/bridge/pixi.ts');

/** Pixi drawing without writing code as it runs, which the pages' security policy forbids. */
const standIns: Plugin = {
  name: 'screenforge-stand-ins',
  enforce: 'pre',
  resolveId: (source) => (/\/codegen$/.test(source) ? pixi : null),
};

export default defineConfig({
  plugins: [bridgeFirst, standIns, tailwindcss(), react()],
  build: {
    outDir: path.resolve(__dirname, 'crates/app/dist'),
    emptyOutDir: true,
    // Nothing older runs the app: it is the system's WebKitGTK.
    target: 'safari17',
    // Embed the recorded click sounds, which cursor/audio.ts decodes, as data URLs.
    assetsInlineLimit: (filePath) =>
      /[\\/]src[\\/]assets[\\/]sounds[\\/]clicks[\\/]/.test(filePath) ? true : undefined,
  },
  resolve: { alias: { src: path.resolve(__dirname, 'src') } },
  server: { host: '127.0.0.1', port: 5183, strictPort: true },
  clearScreen: false,
});
