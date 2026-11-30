// The Rust app's first start, from the outside, on a Hyprland of its own.
// Run with scripts/test-app.sh, which builds it all.
import { spawn, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { Page } from './inspector';

const [binary, work] = process.argv.slice(2);
const data = path.join(work, 'data');
const address = '127.0.0.1:9335';
const env = {
  ...process.env,
  WEBKIT_INSPECTOR_HTTP_SERVER: address,
  SCREENFORGE_DATA_DIR: data,
};

function check(what: string, truth: boolean, found?: unknown): void {
  if (!truth) {
    throw new Error(`${what}${found === undefined ? '' : `, found ${JSON.stringify(found)}`}`);
  }
  console.log(`ok  ${what}`);
}

type Client = { title: string; size: [number, number]; floating: boolean };
const clients = () =>
  JSON.parse(spawnSync('hyprctl', ['-j', 'clients'], { encoding: 'utf8', env }).stdout) as Client[];

async function until<T>(what: string, look: () => T, seconds = 15): Promise<T> {
  for (let attempt = 0; attempt < seconds * 10; attempt++) {
    const found = look();
    if (found) {
      return found;
    }
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  throw new Error(`waited ${seconds} s for ${what}, found ${JSON.stringify(clients())}`);
}

async function tryIt(): Promise<void> {
  const page = await Page.open(address, 'onboarding');
  const next = `document.querySelector('[data-testid="onboarding-primary"]')`;
  await page.until(`!!${next} && !${next}.disabled`);
  const window = await until('the window', () => clients()[0]);
  check('a first start opens one window', clients().length === 1, clients());
  check('which floats', window.floating, window);
  check('and is as wide as it should be', window.size[0] === 600, window);

  const heights = new Set<number>();
  for (let step = 0; step < 2; step++) {
    heights.add(clients()[0].size[1]);
    const before = await page.now<string>('document.body.innerText');
    await page.now(`${next}.click(); 0`);
    await page.until(`document.body.innerText !== ${JSON.stringify(before)} && !${next}.disabled`);
    await new Promise((resolve) => setTimeout(resolve, 800));
  }
  heights.add(clients()[0].size[1]);
  check('it fits its steps', heights.size > 1, [...heights]);

  await page.now("window.screenforge.finishOnboarding('editor'); 0");
  const main = await Page.open(address);
  await main.until('!!window.screenforge');
  await until('the editor alone', () => clients().length === 1 && clients()[0].size[0] > 900);
  check('then the editor opens', true);
  const settings = JSON.parse(fs.readFileSync(path.join(data, 'settings.json'), 'utf8'));
  check('and it is over', settings.onboarding.completed === true, settings);
}

fs.mkdirSync(work, { recursive: true });
const app = spawn(binary, [], { stdio: 'ignore', env });
let failed = false;
try {
  await tryIt();
} catch (error) {
  failed = true;
  console.error(`FAILED: ${(error as Error).message}`);
  const log = path.join(data, 'logs', 'screenforge.log');
  console.error(fs.existsSync(log) ? fs.readFileSync(log, 'utf8') : 'no log');
}
app.kill();
process.exit(failed ? 1 : 0);
