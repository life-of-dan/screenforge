import path from 'node:path';
import { defineConfig, type Plugin } from 'vite';
import electronConfig from './electron.vite.config.mts';

// The Rust app's pages: the same ones, with `window.screenforge` served by crates/app.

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

const ipc = path.resolve(__dirname, 'crates/app/bridge/ipc.ts');
const pixi = path.resolve(__dirname, 'crates/app/bridge/pixi.ts');

const standIns: Plugin = {
  name: 'screenforge-stand-ins',
  enforce: 'pre',
  resolveId(source) {
    if (/\/lib\/ipc-renderer$/.test(source)) {
      return ipc;
    }
    // Drawing without writing code as it runs, which the pages' security policy forbids.
    return /\/codegen$/.test(source) ? pixi : null;
  },
};

export default defineConfig({
  ...electronConfig,
  plugins: [bridgeFirst, standIns, ...(electronConfig.plugins ?? [])],
  build: {
    ...electronConfig.build,
    outDir: path.resolve(__dirname, 'crates/app/dist'),
    emptyOutDir: true,
    // Nothing older runs the app: it is the system's WebKitGTK.
    target: 'safari17',
  },
  server: { host: '127.0.0.1', port: 5183, strictPort: true },
  clearScreen: false,
});
