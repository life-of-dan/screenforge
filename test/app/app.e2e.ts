// The Rust app, from the outside: started, clicked and looked at on a virtual display.
// Run with scripts/test-app.sh, which builds it and gives it a display of its own.
import { spawn, spawnSync, type ChildProcess } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { Page } from './inspector';

const [binary, mcp, work] = process.argv.slice(2);
const data = path.join(work, 'data');
const address = '127.0.0.1:9333';
const recording = path.join(data, 'projects', 'assets', 'demo.mp4');
const exported = path.join(work, 'exported.mp4');

function run(command: string, args: string[]): string {
  const done = spawnSync(command, args, { encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 });
  if (done.status !== 0) {
    throw new Error(`${command}: ${done.stderr}`);
  }
  return done.stdout;
}

function check(what: string, truth: boolean, found?: unknown): void {
  if (!truth) {
    throw new Error(`${what}${found === undefined ? '' : `, found ${JSON.stringify(found)}`}`);
  }
  console.log(`ok  ${what}`);
}

function prepare(): void {
  fs.mkdirSync(path.dirname(recording), { recursive: true });
  run('ffmpeg', [
    ...['-v', 'error', '-f', 'lavfi', '-i', 'color=c=0x20c040:s=1280x720:r=30:d=6'],
    ...['-f', 'lavfi', '-i', 'sine=frequency=440:duration=6', '-c:v', 'libx264'],
    ...['-pix_fmt', 'yuv420p', '-g', '30', '-c:a', 'aac', recording],
  ]);
  const project = {
    id: 'demo',
    name: 'Demo project',
    savedAt: '2026-01-01T00:00:00.000Z',
    thumbnail: '',
    motionVersion: 1,
    zoomClips: [],
    mediaSegments: [
      {
        ...{ id: 'a', timelineStart: 0, timelineEnd: 6, sourceStart: 0, sourceEnd: 6 },
        ...{ videoEnabled: true, audioEnabled: true },
      },
    ],
    motionClips: [{ id: 'm', move: 'tiltIn', start: 0, end: 1, amount: 'default', feel: 'smooth' }],
    result: {
      filePath: recording,
      hasEmbeddedAudio: true,
      duration: 6,
      startTime: 1000,
      mouseData: [{ type: 'move', x: 640, y: 360, timestamp: 1000 }],
      recordingArea: { x: 0, y: 0, width: 1280, height: 720 },
    },
  };
  fs.writeFileSync(path.join(data, 'projects', 'demo.json'), JSON.stringify(project));
  const silent = {
    ...project,
    id: 'silent',
    name: 'Silent project',
    mediaSegments: [{ ...project.mediaSegments[0], audioEnabled: false }],
  };
  fs.writeFileSync(path.join(data, 'projects', 'silent.json'), JSON.stringify(silent));
  // Too large to play at full rate in a webview.
  const large = path.join(path.dirname(recording), 'large.mp4');
  run('ffmpeg', [
    ...['-v', 'error', '-f', 'lavfi', '-i', 'color=c=0x20c040:s=3840x2160:r=60:d=4'],
    ...['-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p', large],
  ]);
  const whole = { ...project.mediaSegments[0], timelineEnd: 4, sourceEnd: 4 };
  const of4K = {
    ...{ ...project, id: 'large', name: 'Large project', mediaSegments: [whole] },
    result: { ...project.result, filePath: large, duration: 4 },
  };
  fs.writeFileSync(path.join(data, 'projects', 'large.json'), JSON.stringify(of4K));
  fs.writeFileSync(
    path.join(data, 'settings.json'),
    '{"language":"en","lastSeenVersion":"99.0.0"}',
  );
  fs.writeFileSync(path.join(work, 'secret.txt'), 'secret');

  // An engine that hears the same thing every time, and a model of the right size for it.
  const engine = path.join(work, 'engine');
  const said = [
    { event: 'ready', device: 'a pretend GPU' },
    { event: 'progress', value: 0.5 },
    {
      event: 'segment',
      start: 0,
      end: 3,
      tokens: [
        { bytes: [...Buffer.from(' Hello')], end: 1 },
        { bytes: [...Buffer.from(' there.')], end: 2 },
      ],
    },
    { event: 'done', language: 'en' },
  ];
  const lines = said.map((event) => `echo '${JSON.stringify(event)}'`).join('\n');
  fs.writeFileSync(engine, `#!/bin/sh\ncat > /dev/null\n${lines}\n`, { mode: 0o755 });
  fs.mkdirSync(path.join(data, 'whisper-models'));
  fs.truncateSync(
    fs.openSync(path.join(data, 'whisper-models', 'ggml-base-q8_0.bin'), 'w'),
    81768585,
  );
}

function start(): ChildProcess {
  return spawn(binary, [], {
    stdio: ['ignore', 'inherit', 'inherit'],
    env: {
      ...process.env,
      WEBKIT_INSPECTOR_HTTP_SERVER: address,
      SCREENFORGE_DATA_DIR: data,
      SCREENFORGE_CAPTIONS: path.join(work, 'engine'),
    },
  });
}

/** The color of the screen at a place, as drawn. */
function pixel(x: number, y: number): [number, number, number] {
  const shot = spawnSync('import', [
    '-window',
    'root',
    '-crop',
    `1x1+${x}+${y}`,
    '-depth',
    '8',
    'rgb:-',
  ]);
  return [shot.stdout[0], shot.stdout[1], shot.stdout[2]];
}

/** Calls tools of the MCP server, as Claude does. */
class Claude {
  private next = 1;
  private readonly waiting = new Map<number, (reply: unknown) => void>();
  private readonly server = spawn(mcp, [], {
    stdio: ['pipe', 'pipe', 'inherit'],
    env: {
      ...process.env,
      SCREENFORGE_DATA_DIR: data,
      SCREENFORGE_CAPTIONS: path.join(work, 'engine'),
    },
  });

  constructor() {
    let rest = '';
    this.server.stdout.on('data', (bytes: Buffer) => {
      const lines = (rest + bytes.toString()).split('\n');
      rest = lines.pop() ?? '';
      for (const line of lines.filter(Boolean)) {
        const reply = JSON.parse(line) as { id: number };
        this.waiting.get(reply.id)?.(reply);
      }
    });
  }

  private ask<T>(method: string, params: object): Promise<T> {
    const id = this.next++;
    this.send({ id, method, params });
    return new Promise((resolve, reject) => {
      setTimeout(() => reject(new Error(`${method} was not answered`)), 30_000);
      this.waiting.set(id, (reply) => resolve((reply as { result: T }).result));
    });
  }

  private send(message: object): void {
    this.server.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', ...message })}\n`);
  }

  async start(): Promise<void> {
    await this.ask('initialize', {
      protocolVersion: '2025-06-18',
      capabilities: {},
      clientInfo: { name: 'test', version: '1' },
    });
    this.send({ method: 'notifications/initialized' });
  }

  async call<T>(name: string, words: object): Promise<T> {
    type Reply = { isError?: boolean; content: { text: string }[] };
    const reply = await this.ask<Reply>('tools/call', { name, arguments: words });
    if (reply.isError) {
      throw new Error(reply.content[0].text);
    }
    return JSON.parse(reply.content[0].text) as T;
  }

  stop(): void {
    this.server.kill();
  }
}

const isGreen = ([r, g, b]: number[]) => g > 150 && r < 90 && b < 120;

const clickText = (page: Page, text: string) =>
  page.until(
    `(() => { const found = [...document.querySelectorAll('*')].filter((element) =>
        element.children.length === 0 && element.textContent.trim() === ${JSON.stringify(text)});
      const last = found.map((element) => element.closest('button') ?? element).pop();
      if (!last || last.disabled) { return false; } last.click(); return true; })()`,
  );

async function tryIt(page: Page): Promise<void> {
  await page.until("document.body.innerText.includes('Demo project')");
  check('the library lists the project', true);

  const font = await page.run<string>(
    `document.fonts.load('12px Geist').then((faces) => faces.map((face) => face.status).join())`,
  );
  check('its font is its own', font === 'loaded', font);

  const settings = await page.run<{ language: string }>(
    "window.screenforge.saveSettings({ language: 'de' })",
  );
  check('settings are saved', settings.language === 'de', settings);
  await page.run("window.screenforge.saveSettings({ language: 'en' })");

  // ── Media ────────────────────────────────────────────────────────────────
  const media = (file: string) =>
    page.run<string>(
      `fetch(window.screenforge.mediaBase + encodeURIComponent(${JSON.stringify(file)}))
         .then((reply) => reply.status + ' ' + reply.headers.get('content-length'),
               (error) => 'refused')`,
    );
  const size = fs.statSync(recording).size;
  check('recordings are served', (await media(recording)) === `200 ${size}`);
  const secret = await media(path.join(work, 'secret.txt'));
  check('other files are not', secret === 'refused' || secret.startsWith('403'), secret);

  // ── Preview ──────────────────────────────────────────────────────────────
  await clickText(page, 'Demo project');
  await page.until("document.querySelector('video')?.readyState >= 2");
  await page.now(
    "document.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', code: 'Space', bubbles: true }))",
  );
  const time = 'Number(/([\\d.]+)s \\/ 6\\.0s/.exec(document.body.innerText)?.[1] ?? 0)';
  await page.until(`${time} >= 2`, 15);
  check('the project plays', true);
  const box = await page.now<number[]>(
    `(() => { const box = document.querySelector('canvas').getBoundingClientRect();
        return JSON.stringify([box.x + box.width / 2, box.y + box.height / 3]); })()`,
  );
  const [x, y] = JSON.parse(String(box)).map(Math.round);
  const shown = pixel(x, y);
  check('the preview shows the recording', isGreen(shown), shown);
  await page.now(
    "document.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', code: 'Space', bubbles: true }))",
  );

  // WebKitGTK stops muted videos that it thinks no one can see.
  await clickText(page, 'Silent project');
  await page.until("document.querySelector('video')?.readyState >= 2");
  await new Promise((resolve) => setTimeout(resolve, 1500));
  const from = await page.now<number>("document.querySelector('video').currentTime");
  await page.now(
    "document.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', code: 'Space', bubbles: true }))",
  );
  await page.until(`document.querySelector('video').currentTime >= ${from + 1}`, 10);
  check('a clip with its sound off plays', true);
  await page.now(
    "document.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', code: 'Space', bubbles: true }))",
  );
  await page.until("document.querySelector('video').paused");
  await clickText(page, 'Demo project');

  // ── Large recordings ─────────────────────────────────────────────────────
  await clickText(page, 'Large project');
  await page.until("document.querySelector('video')?.videoWidth >= 1920");
  await page.now("document.querySelector('video').currentTime = 2; 0");
  await page.until("document.querySelector('video')?.videoWidth === 1920", 30);
  check('a large recording gets a smaller copy to edit with', true);
  await page.until("Math.abs(document.querySelector('video').currentTime - 2) < 0.05");
  check('which goes on from where it was', true);
  const frame = await page.run<number[]>(
    `window.screenforge.getProjects().then((all) => all.find((one) => one.id === 'large'))
       .then((project) => window.screenforge.renderFrame(project, 1))
       .then((frame) => [frame.width, frame.height, frame.png.length])`,
  );
  check('a frame of it is as large as it was recorded', frame[0] === 3840, frame);
  check('its file is not kept', fs.readdirSync(path.join(data, 'captures')).length === 0);
  await clickText(page, 'Silent project');
  await clickText(page, 'Large project');
  await page.until("document.querySelector('video')?.videoWidth === 1920");
  check('the copy is used again', fs.readdirSync(path.join(data, 'previews')).length === 1);
  await clickText(page, 'Demo project');
  await page.until("document.querySelector('video')?.videoWidth === 1280");

  // ── Claude ───────────────────────────────────────────────────────────────
  const claude = new Claude();
  await claude.start();
  type Read = { revision: string; zooms: unknown[]; name: string };
  const read = (id: string) => claude.call<Read>('get_project', { id });
  const zoom = [{ op: 'add_zoom', start: 1, end: 3 }];
  const seen = await read('demo');
  await claude.call('edit_project', { id: 'demo', revision: seen.revision, operations: zoom });
  await page.until("document.body.innerText.includes('Claude edited this project')");
  check('an edit shows in the open project', true);
  check('and is saved', (await read('demo')).zooms.length === 1);
  const stale = await claude
    .call('edit_project', { id: 'demo', revision: seen.revision, operations: zoom })
    .then(
      () => 'it was made',
      (error: Error) => error.message,
    );
  check('one of an earlier version is refused', stale.includes('saved again'), stale);
  await page.now(
    `document.dispatchEvent(new KeyboardEvent('keydown', { key: 'z', code: 'KeyZ', ctrlKey: true, bubbles: true }))`,
  );
  const undone = await read('demo');
  check('the person can undo it, which Claude sees at once', undone.zooms.length === 0, undone);
  await claude.call('edit_project', {
    id: 'demo',
    revision: undone.revision,
    operations: zoom,
  });
  await claude.call('undo_edit', { id: 'demo' });
  check('and so can Claude', (await read('demo')).zooms.length === 0);
  const other = await read('silent');
  const named = [{ op: 'rename', name: 'Renamed by Claude' }];
  await claude.call('edit_project', { id: 'silent', revision: other.revision, operations: named });
  await page.until("document.body.innerText.includes('Renamed by Claude')");
  check('a project that is not open is changed in the list', true);
  const made = await claude.call<{ language: string }>('caption_project', { id: 'demo' });
  const said = await claude.call<{ lines: { text: string }[] }>('get_transcript', { id: 'demo' });
  check('Claude can caption it', said.lines[0]?.text === 'Hello there.', [made, said]);
  claude.stop();

  // ── Captions ─────────────────────────────────────────────────────────────
  await page.now(
    `(() => { window.__heard = [];
        window.screenforge.onTranscribeProgress((now) => window.__heard.push(now.stage)); })()`,
  );
  await new Promise((resolve) => setTimeout(resolve, 300));
  const captions = await page.run<{ text: string; words: unknown[] }[]>(
    `window.screenforge.transcribeAudio(${JSON.stringify(recording)}, 'base', 'en')`,
  );
  check(
    'captions are made',
    captions.length === 1 && captions[0].text === 'Hello there.',
    captions,
  );
  const heard = await page.now<string>('window.__heard.join()');
  check('their progress is told', heard.includes('transcribing'), heard);

  // ── Export ───────────────────────────────────────────────────────────────
  const request = JSON.stringify({
    jobId: 'job',
    outputPath: exported,
    settings: {
      ...{ quality: 'balanced', format: 'mp4', resolution: '720p', fps: 30 },
      ...{ includeAudio: true, audioBitrateKbps: 128, burnCaptions: true },
    },
  });
  const ask = (project: string) =>
    page.run<{ outputPath: string }>(
      `window.screenforge.getProjects().then((all) => all.find((one) => one.id === 'demo')).then((project) => window.screenforge.renderProject(
         { ...${request}, project: ${project} }))`,
      120,
    );
  const refused = await ask(
    `{ ...project, zoomClips: [{ id: 'z', start: 0, end: 1, scale: 2, cx: 0, cy: 0,
         easeIn: 0.1, easeOut: 0.1, mode: 'manual', preset: 'spiral' }] }`,
  ).then(
    () => 'it was exported',
    (error: Error) => error.message,
  );
  check('what cannot be drawn is refused by name', refused.includes('spiral'), refused);
  const captioned = `{ ...project, captions: { captionsEnabled: true, segments: ${JSON.stringify(captions)} } }`;
  const done = await ask(captioned);
  check('the project is exported', done.outputPath === exported);
  const probe = run('ffprobe', [
    ...['-v', 'error', '-show_entries', 'stream=codec_type,width,height,nb_frames'],
    ...['-of', 'csv=p=0', exported],
  ]);
  check(
    'with its picture and sound',
    /video,1280,720,180/.test(probe) && /audio/.test(probe),
    probe,
  );

  // ── Saving ───────────────────────────────────────────────────────────────
  const saved = await page.run<{ result: { filePath: string } }>(
    `window.screenforge.getProjects().then((all) => all.find((one) => one.id === 'demo')).then((project) =>
       window.screenforge.saveProject({ ...project, id: 'copy', name: 'A copy' }))`,
  );
  check('a project is saved with its own recording', fs.existsSync(saved.result.filePath));
  await page.run("window.screenforge.deleteProject('copy')");
  check('and deleted with it', !fs.existsSync(saved.result.filePath));
  check('the first is untouched', fs.existsSync(recording));

  const missing = await page.run<string>(
    `window.screenforge.startRecording('screen:0', null).then(() => 'it started', (error) => error.message)`,
  );
  check('recording elsewhere says what it needs', missing === 'Recording needs Hyprland', missing);
}

prepare();
const app = start();
let failed = false;
let page: Page | null = null;
try {
  page = await Page.open(address);
  await tryIt(page);

  const log = fs.readFileSync(path.join(data, 'logs', 'screenforge.log'), 'utf8');
  const errors = log.split('\n').filter((line) => line.includes('renderer.'));
  check('no page had an error', errors.length === 0, errors.slice(0, 2));

  const second = start();
  const code = await new Promise((resolve) => {
    second.once('exit', resolve);
    setTimeout(() => resolve('still running'), 15_000);
  });
  second.kill();
  check('a second start ends by itself', code === 0, code);
  check('and leaves the first running', app.exitCode === null);
} catch (error) {
  failed = true;
  console.error(`FAILED: ${(error as Error).message}`);
  const state = `JSON.stringify([...document.querySelectorAll('video')].map((v) =>
    [v.currentTime, v.paused, v.seeking, v.readyState, v.volume, v.error?.message]))
    + ' ' + document.body.innerText.slice(0, 200).replaceAll('\\n', ' / ')`;
  console.error(await page?.now<string>(state).catch(() => 'the page does not answer'));
  console.error(fs.readFileSync(path.join(data, 'logs', 'screenforge.log'), 'utf8'));
}
app.kill();
process.exit(failed ? 1 : 0);
