// Recording with the Rust app, from the outside: on a Hyprland of its own, with a real pointer.
// Run with scripts/test-app.sh, which builds it all.
import { spawn, spawnSync, type ChildProcess } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { Page } from './inspector';

const [binary, pointer, work] = process.argv.slice(2);
const data = path.join(work, 'data');
const address = '127.0.0.1:9334';
const env = {
  ...process.env,
  WEBKIT_INSPECTOR_HTTP_SERVER: address,
  SCREENFORGE_DATA_DIR: data,
  SCREENFORGE_CAMERA: 'lavfi:color=c=0x2040c0:s=1280x720:r=30',
};

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

function run(command: string, args: string[]): string {
  const done = spawnSync(command, args, { encoding: 'utf8', maxBuffer: 64 * 1024 * 1024, env });
  if (done.status !== 0) {
    throw new Error(`${command} ${args.join(' ')}: ${done.stderr}`);
  }
  return done.stdout;
}

function check(what: string, truth: boolean, found?: unknown): void {
  if (!truth) {
    throw new Error(`${what}${found === undefined ? '' : `, found ${JSON.stringify(found)}`}`);
  }
  console.log(`ok  ${what}`);
}

const hyprctl = <T>(what: string): T => JSON.parse(run('hyprctl', ['-j', what])) as T;

/** Does things with the pointer: move X Y, click, drag X Y X Y, wait MS. */
const point = (...words: (string | number)[]) => run(pointer, words.map(String));

/** The same, and the pointer stays a while: it is gone when the program that moves it ends. */
const hold = (...words: (string | number)[]) => {
  spawn(pointer, [...words, 'wait', 3000].map(String), { env, stdio: 'ignore' });
};

async function until<T>(what: string, look: () => T | Promise<T>, seconds = 15): Promise<T> {
  for (let attempt = 0; attempt < seconds * 10; attempt++) {
    const found = await look();
    if (found) {
      return found;
    }
    await sleep(100);
  }
  throw new Error(`waited ${seconds} s for ${what}`);
}

type Layers = Record<string, { levels: Record<string, { namespace: string }[]> }>;
const layers = () =>
  Object.values(hyprctl<Layers>('layers')).flatMap((monitor) =>
    Object.values(monitor.levels)
      .flat()
      .filter((layer) => layer.namespace === 'screenforge'),
  ).length;

type Client = { address: string; title: string; at: [number, number]; size: [number, number] };
const clients = () => hyprctl<Client[]>('clients');

/** The middle of an element of an overlay that covers the monitor, on the screen. */
const middle = (page: Page, selector: string) =>
  page.until<{ x: number; y: number }>(
    `(() => { const found = document.querySelector(${JSON.stringify(selector)});
      if (!found) { return null; }
      const r = found.getBoundingClientRect();
      return { x: Math.round(r.x + r.width / 2), y: Math.round(r.y + r.height / 2) }; })()`,
  );

async function click(page: Page, selector: string): Promise<void> {
  // The first move makes all of the overlay take the pointer, as a hand's would on its way.
  const { x, y } = await middle(page, selector);
  point('move', x - 2, y, 'wait', 400, 'move', x, y, 'wait', 100, 'click');
}

type Stream = { codec_type: string; codec_name: string; width: number; height: number };
type Probed = { streams: Stream[]; format: { duration: string } };
const probe = (file: string) =>
  JSON.parse(
    run('ffprobe', ['-v', 'error', '-of', 'json', '-show_streams', '-show_format', file]),
  ) as Probed;

/** The color in the middle of a video, some seconds into it. */
function color(file: string, at: number): number[] {
  const done = spawnSync(
    'ffmpeg',
    [
      ...['-v', 'error', '-ss', String(at), '-i', file, '-frames:v', '1'],
      ...['-vf', 'crop=2:2:iw/2:ih/2', '-pix_fmt', 'rgb24', '-f', 'rawvideo', '-'],
    ],
    { env },
  );
  return [...done.stdout.subarray(0, 3)];
}

type Loaded = {
  filePath: string;
  cameraPath?: string;
  duration: number;
  startTime: number;
  hasEmbeddedAudio: boolean;
  recordingArea: { x: number; y: number; width: number; height: number };
  captureSource?: { kind: string };
  mouseData: { type: string; x?: number; y?: number; timestamp: number }[];
};

/** The recording the editor was given. */
async function loaded(main: Page): Promise<Loaded> {
  return main.until<Loaded>('window.__loaded && window.__loaded.shift()', 40);
}

async function openToolbar(main: Page): Promise<Page> {
  await main.now('window.screenforge.showToolbar(); 0');
  const page = await Page.open(address, 'toolbar');
  await page.until("!!document.querySelector('[data-toolbar-drag-handle]')");
  await sleep(800);
  return page;
}

async function tryIt(main: Page, pattern: () => ChildProcess): Promise<void> {
  await main.until('!!window.screenforge');
  await main.now(
    `window.__loaded = []; window.__stills = [];
     window.screenforge.onRecordingLoad((result) => window.__loaded.push(result));
     window.screenforge.onScreenshotCaptured((still) => window.__stills.push({
       kind: still.kind, width: still.width, height: still.height, bytes: still.png.length,
       title: still.windowTitle ?? null })); 0`,
  );
  const screens = await main.run<{ id: string }[]>('window.screenforge.getSources()');
  check(
    'recording is there',
    screens.some((source) => source.id.startsWith('screen')),
    screens,
  );

  // ── The toolbar ──────────────────────────────────────────────────────────
  pattern();
  const window = await until('the test window', () =>
    clients().find((client) => client.title === 'pattern'),
  );
  let toolbar = await openToolbar(main);
  check('the toolbar is a layer over the monitor', layers() === 1);
  await until('the editor to hide', () => !clients().some((c) => c.title === 'Screenforge'));
  check('the editor makes way for it', true);

  // Clicks go through it everywhere else.
  point('move', 640, 200, 'wait', 200, 'click');
  const under = hyprctl<{ title: string }>('activewindow').title;
  check('clicks go through to the windows under it', under === 'pattern', under);

  type Source = { id: string; appName?: string; thumbnail: string | null; displayId?: string };
  const sources = await toolbar.run<Source[]>('window.screenforge.getSources()');
  const listed = sources.find((source) => source.id === `window:${window.address}`);
  check('windows are listed with pictures', !!listed?.thumbnail?.startsWith('data:image/png'));
  check(
    'monitors are listed',
    sources.some((source) => source.id.startsWith('screen:')),
  );

  // ── A monitor ────────────────────────────────────────────────────────────
  await click(toolbar, '[aria-label="Record"]');
  await toolbar.until("document.body.innerText.includes('Starting in')");
  check('a click on Record counts down', true);
  // It makes way first, so that it is not in the picture.
  await until('the recording to start', () => layers() === 0, 10);
  await toolbar.until("!!localStorage.getItem('sf:recording-start')");
  point('move', 300, 300, 'wait', 300, 'move', 500, 400, 'wait', 300, 'move', 640, 200);
  await sleep(1800);
  run(binary, ['stop']);
  const result = await loaded(main);
  let found = probe(result.filePath);
  const video = found.streams.find((stream) => stream.codec_type === 'video');
  check(
    'the monitor is recorded at its size',
    video?.codec_name === 'h264' && video.width === 1280 && video.height === 720,
    video,
  );
  check(
    'its length is what the editor is told',
    result.duration > 2 && Math.abs(Number(found.format.duration) - result.duration) < 0.1,
    result.duration,
  );
  check(
    'what the computer plays is recorded',
    found.streams.some((stream) => stream.codec_type === 'audio'),
  );
  const [red, green, blue] = color(result.filePath, 1.5);
  check('it shows what was on screen', green > 120 && red < 90 && blue < 110, [red, green, blue]);
  const moves = result.mouseData.filter((event) => event.type === 'move');
  check(
    'the pointer is followed',
    moves.some((move) => move.x === 500 && move.y === 400) &&
      moves.every((move) => move.timestamp >= result.startTime),
    moves.length,
  );
  check('it remembers it was a monitor', result.captureSource?.kind === 'display');
  await until('the editor to come back', () => clients().some((c) => c.title === 'Screenforge'));

  // ── A window, pointed at ─────────────────────────────────────────────────
  toolbar = await openToolbar(main);
  const picking = toolbar.run<string>('window.screenforge.pickWindow()');
  const picker = await Page.open(address, 'window-picker');
  await picker.until("document.body.innerText.includes('Esc to cancel')");
  await sleep(800);
  const at = await until('the test window', () =>
    clients().find((client) => client.title === 'pattern'),
  );
  hold('move', at.at[0] + 50, at.at[1] + 50, 'move', at.at[0] + 60, at.at[1] + 60);
  await picker.until('!!document.querySelector(\'[data-testid="picked-window"]\')');
  check('the window under the pointer is lit', true);
  point('move', at.at[0] + 70, at.at[1] + 70, 'click');
  check('a click picks it', (await picking) === `window:${at.address}`);
  await until('the picker to close', () => layers() === 1);

  // With a camera, paused in the middle.
  await toolbar.run('window.screenforge.nativeDevices.openCamera(null)');
  await until('the camera to show', () => layers() === 2);
  await toolbar.run(
    `window.screenforge.startRecording(${JSON.stringify(`window:${at.address}`)}, null)`,
  );
  check('the toolbar stays while a window is recorded', layers() === 2);
  await sleep(1500);
  await toolbar.now('window.screenforge.pauseRecording(); 0');
  await sleep(1500);
  await toolbar.now('window.screenforge.resumeRecording(); 0');
  await sleep(1000);
  type Stopped = {
    filePath: string;
    cameraPath: string;
    durationMs: number;
    captureBoundsTimeline: { x: number; width: number }[];
  };
  const stopped = await toolbar.run<Stopped>('window.screenforge.stopRecording()');
  found = probe(stopped.filePath);
  const size = found.streams.find((stream) => stream.codec_type === 'video');
  check(
    'a window is recorded at its size',
    Math.abs((size?.width ?? 0) - at.size[0]) < 2 && Math.abs((size?.height ?? 0) - at.size[1]) < 2,
    [size?.width, size?.height, at.size],
  );
  check('pauses are left out', stopped.durationMs > 2200 && stopped.durationMs < 3400, stopped);
  check('where the window was is kept', stopped.captureBoundsTimeline[0].x === at.at[0]);
  const camera = Number(probe(stopped.cameraPath).format.duration);
  check('the camera is as long', Math.abs(camera * 1000 - stopped.durationMs) < 150, camera);
  check('it is the camera', color(stopped.cameraPath, 1)[2] > 150, color(stopped.cameraPath, 1));
  await toolbar.run('window.screenforge.nativeDevices.closeCamera()');
  await until('the camera to close', () => layers() === 1);

  // ── An area ──────────────────────────────────────────────────────────────
  const selecting = toolbar.run<{ x: number; width: number; display: { id: number } } | null>(
    "window.screenforge.openAreaSelector('record', null)",
  );
  const selector = await Page.open(address, 'area-selector');
  await selector.until('document.body.innerText.length > 0');
  await sleep(800);
  point('drag', 320, 180, 800, 450, 'wait', 300);
  // The click closes the page, so it is answered first.
  await selector.until(
    `(() => { const button = [...document.querySelectorAll('button')].find((b) =>
        /record/i.test(b.textContent) || /record/i.test(b.ariaLabel ?? ''));
      if (!button) { return false; } setTimeout(() => button.click(), 100); return true; })()`,
  );
  const area = await selecting;
  check('an area is drawn', !!area && Math.abs(area.width - 480) < 4, area);
  await toolbar.run(`window.screenforge.startRecording('screen:0', ${JSON.stringify(area)})`);
  await sleep(1200);
  const cut = await toolbar.run<Stopped & { recordingArea: Loaded['recordingArea'] }>(
    'window.screenforge.stopRecording()',
  );
  const piece = probe(cut.filePath).streams.find((stream) => stream.codec_type === 'video');
  check(
    'only the area is recorded',
    Math.abs((piece?.width ?? 0) - 480) < 4 && Math.abs((piece?.height ?? 0) - 270) < 4,
    [piece?.width, piece?.height],
  );
  check('and it knows where it was', Math.abs(cut.recordingArea.x - 320) < 4, cut.recordingArea);

  // ── A window that closes ─────────────────────────────────────────────────
  await toolbar.now(
    `window.__lost = 0; window.screenforge.onRecordingSourceLost(() => window.__lost++); 0`,
  );
  await toolbar.run(
    `window.screenforge.startRecording(${JSON.stringify(`window:${at.address}`)}, null)`,
  );
  await sleep(1000);
  run('pkill', ['ffplay']);
  await toolbar.until('window.__lost > 0', 15);
  check('a window that closes ends its recording', true);
  const kept = await toolbar.run<Stopped>('window.screenforge.stopRecording()');
  check('and what there was is kept', kept.durationMs > 800, kept.durationMs);

  // ── Discarding, screenshots ──────────────────────────────────────────────
  const files = () => fs.readdirSync(path.join(data, 'recordings'));
  const before = files().length;
  await toolbar.run("window.screenforge.startRecording('screen:0', null)");
  await until("the recording's file", () => files().length > before);
  await toolbar.run('window.screenforge.discardRecording()');
  check('a discarded recording leaves no file', files().length === before, files());
  check('and the toolbar comes back', layers() === 1);

  pattern();
  await until('the test window', () => clients().some((client) => client.title === 'pattern'));
  // The toolbar is closed by it, so there is no one to hear how it went.
  await toolbar.now(
    "window.screenforge.captureScreenshot({ kind: 'display', sourceId: 'screen:0' }); 0",
  );
  type Shot = { kind: string; width: number; height: number; bytes: number };
  const still = await main.until<Shot>('window.__stills.shift()');
  check('a screenshot reaches the editor', still.width === 1280 && still.bytes > 1000, still);
  check('its file is not kept', fs.readdirSync(path.join(data, 'captures')).length === 0);

  // ── Notes ────────────────────────────────────────────────────────────────
  toolbar = await openToolbar(main);
  await toolbar.now('window.screenforge.toggleTeleprompter(); 0');
  await until('the teleprompter', () => layers() === 2);
  const prompter = await Page.open(address, 'teleprompter');
  await prompter.until('document.body.innerText.length > 0');
  type Placed = { x: number; y: number; w: number };
  const place = () =>
    Object.values(hyprctl<Record<string, { levels: Record<string, Placed[]> }>>('layers'))
      .flatMap((monitor) => Object.values(monitor.levels).flat())
      .find((layer) => layer.w === 480);
  const start = await until('the teleprompter', place);
  check('the teleprompter opens in the middle', Math.abs(start.x - 400) < 2, start);
  point('drag', start.x + 200, start.y + 15, start.x + 300, start.y + 75, 'wait', 400);
  const end = place() ?? start;
  check(
    'it can be dragged',
    Math.abs(end.x - start.x - 100) < 30 && Math.abs(end.y - start.y - 60) < 30,
    [start, end],
  );
  await toolbar.now('window.screenforge.closeTeleprompter(); 0');
  await until('the teleprompter to close', () => layers() === 1);
  check('and closed', true);
  await toolbar.now('window.screenforge.showMain(); 0');
  await until('the toolbar to close', () => layers() === 0);

  const log = fs
    .readdirSync(path.join(data, 'logs'))
    .map((file) => fs.readFileSync(path.join(data, 'logs', file), 'utf8'))
    .join('');
  const faults = log.split('\n').filter((line) => line.includes('renderer.'));
  check('no page had an error', faults.length === 0, faults.slice(0, 3));
}

fs.mkdirSync(path.join(data, 'projects'), { recursive: true });
fs.writeFileSync(path.join(data, 'settings.json'), '{"language":"en","lastSeenVersion":"99.0.0"}');
const started: ChildProcess[] = [];
const keep = (child: ChildProcess) => {
  started.push(child);
  return child;
};
const pattern = () =>
  keep(
    spawn(
      'ffplay',
      [
        ...['-loglevel', 'quiet', '-window_title', 'pattern', '-f', 'lavfi'],
        // Green, with a white square running along its top.
        `color=c=black:s=640x360:r=60,format=gbrp,geq=${['r', 'g', 'b']
          .map((name, index) => {
            const square = 'lt(mod(X+N*4,640),20)*lt(Y,20)';
            return `${name}='if(${square},255,${[32, 192, 64][index]})'`;
          })
          .join(':')}`,
      ],
      { env: { ...env, SDL_VIDEODRIVER: 'wayland', SDL_VIDEO_DRIVER: 'wayland' }, stdio: 'ignore' },
    ),
  );
keep(spawn(binary, [], { stdio: ['ignore', 'ignore', 'ignore'], env }));
let failed = false;
try {
  await tryIt(await Page.open(address), pattern);
} catch (error) {
  failed = true;
  console.error('FAILED', error);
  const logs = path.join(data, 'logs');
  for (const file of fs.existsSync(logs) ? fs.readdirSync(logs) : []) {
    console.error(fs.readFileSync(path.join(logs, file), 'utf8').split('\n').slice(-25).join('\n'));
  }
  spawnSync('grim', [path.join(work, 'failed.png')], { env });
}
for (const child of started) {
  child.kill();
}
process.exit(failed ? 1 : 0);
