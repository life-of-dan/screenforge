// Starts the Rust app from source: Vite for the pages, which reload as they change, and the app.
import { spawn } from 'node:child_process';

const captions = spawn('cargo', ['build', '-p', 'screenforge-captions', '--features', 'vulkan'], {
  stdio: 'inherit',
});
// Without it the app still runs, and says that captions are not installed.
await new Promise((done) => captions.once('exit', done));

const pages = spawn('bunx', ['vite', '-c', 'vite.app.config.mts'], { stdio: 'inherit' });
for (let attempt = 0; attempt < 100; attempt++) {
  const up = await fetch('http://127.0.0.1:5183/').then(
    () => true,
    () => false,
  );
  if (up) {
    break;
  }
  await new Promise((done) => setTimeout(done, 100));
}

const app = spawn('cargo', ['run', '-p', 'screenforge-app'], { stdio: 'inherit' });
app.once('exit', (code) => {
  pages.kill();
  process.exit(code ?? 1);
});
for (const signal of ['SIGINT', 'SIGTERM']) {
  process.once(signal, () => app.kill(signal));
}
