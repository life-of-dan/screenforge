/**
 * Hyprland's IPC socket: where the pointer is, and where each monitor sits.
 *
 * Hyprland's screen-share portal (xdg-desktop-portal-hyprland) can hide the
 * pointer from the picture but cannot report where it is, which other
 * desktops' portals do. Hyprland itself answers that over its IPC socket, so
 * on Hyprland the app asks it instead. Each request is one connection: write
 * the command, then read the answer until Hyprland closes it.
 */

import fs from 'node:fs';
import net from 'node:net';
import path from 'node:path';

export interface HyprlandRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

const REQUEST_TIMEOUT_MS = 1000;
// Bigger than any answer asked for here; past it the socket is not Hyprland's.
const MAX_ANSWER_BYTES = 1024 * 1024;

/** The IPC socket of the Hyprland session this app runs in, or null outside Hyprland. */
export function getHyprlandSocketPath(env: NodeJS.ProcessEnv = process.env): string | null {
  const signature = env.HYPRLAND_INSTANCE_SIGNATURE?.trim();
  if (!signature || signature.includes('/') || signature.includes('..')) {
    return null;
  }
  const candidates = [
    ...(env.XDG_RUNTIME_DIR ? [path.join(env.XDG_RUNTIME_DIR, 'hypr', signature)] : []),
    // Hyprland before 0.40 kept it here.
    path.join('/tmp', 'hypr', signature),
  ].map((dir) => path.join(dir, '.socket.sock'));
  return candidates.find((candidate) => fs.existsSync(candidate)) ?? null;
}

/** Sends one command (such as `j/cursorpos`) and resolves with Hyprland's answer. */
export function hyprlandRequest(
  socketPath: string,
  command: string,
  timeoutMs: number = REQUEST_TIMEOUT_MS,
): Promise<string> {
  return new Promise((resolve, reject) => {
    const chunks: Buffer[] = [];
    let size = 0;
    const socket = net.createConnection(socketPath);
    socket.setTimeout(timeoutMs, () => {
      socket.destroy(new Error(`Hyprland did not answer "${command}".`));
    });
    socket.on('connect', () => {
      socket.write(command);
    });
    socket.on('data', (chunk: Buffer) => {
      size += chunk.length;
      if (size > MAX_ANSWER_BYTES) {
        socket.destroy(new Error(`Hyprland's answer to "${command}" is too long.`));
        return;
      }
      chunks.push(chunk);
    });
    socket.on('error', reject);
    socket.on('close', (hadError) => {
      if (!hadError) {
        resolve(Buffer.concat(chunks).toString('utf8'));
      }
    });
  });
}

function parseJson(text: string): unknown {
  try {
    return JSON.parse(text);
  } catch {
    return null;
  }
}

function isFiniteNumber(value: unknown): value is number {
  return typeof value === 'number' && Number.isFinite(value);
}

/** The pointer position in an answer to `j/cursorpos`, in the desktop's logical coordinates. */
export function parseHyprlandCursor(text: string): { x: number; y: number } | null {
  const value = parseJson(text) as Record<string, unknown> | null;
  return value && isFiniteNumber(value.x) && isFiniteNumber(value.y)
    ? { x: value.x, y: value.y }
    : null;
}

/**
 * Where the monitor named `name` sits on the desktop, in logical coordinates, from an answer to
 * `j/monitors`. Hyprland gives a monitor's position in logical coordinates but its size in
 * pixels, before scale and rotation.
 */
export function parseHyprlandMonitorRect(text: string, name: string): HyprlandRect | null {
  const monitors = parseJson(text);
  if (!Array.isArray(monitors)) {
    return null;
  }
  const monitor = monitors.find(
    (entry): entry is Record<string, unknown> =>
      !!entry && typeof entry === 'object' && (entry as Record<string, unknown>).name === name,
  );
  if (
    !monitor ||
    !isFiniteNumber(monitor.x) ||
    !isFiniteNumber(monitor.y) ||
    !isFiniteNumber(monitor.width) ||
    !isFiniteNumber(monitor.height) ||
    monitor.width <= 0 ||
    monitor.height <= 0
  ) {
    return null;
  }
  const scale = isFiniteNumber(monitor.scale) && monitor.scale > 0 ? monitor.scale : 1;
  // Transforms 1, 3, 5 and 7 turn the monitor a quarter, so its sides swap.
  const turned = isFiniteNumber(monitor.transform) && monitor.transform % 2 === 1;
  const width = (turned ? monitor.height : monitor.width) / scale;
  const height = (turned ? monitor.width : monitor.height) / scale;
  return { x: monitor.x, y: monitor.y, width, height };
}

export interface HyprlandPointerPoller {
  /** How often to ask, from now on. */
  setIntervalMs: (intervalMs: number) => void;
  stop: () => void;
}

/**
 * Asks Hyprland where the pointer is, every `intervalMs`, one request at a time. `onMove` hears
 * each new position while the pointer is on `screen`, the way a portal reports it; `onError`
 * hears the first failed request, and asking goes on.
 */
export function pollHyprlandPointer(options: {
  socketPath: string;
  screen: HyprlandRect;
  intervalMs: number;
  onMove: (x: number, y: number) => void;
  onError?: (error: Error) => void;
}): HyprlandPointerPoller {
  const { socketPath, screen, onMove, onError } = options;
  let intervalMs = options.intervalMs;
  let stopped = false;
  let timer: ReturnType<typeof setTimeout> | null = null;
  let lastX = Number.NaN;
  let lastY = Number.NaN;
  let reportedError = false;

  const poll = async () => {
    timer = null;
    const startedAt = Date.now();
    try {
      const pointer = parseHyprlandCursor(await hyprlandRequest(socketPath, 'j/cursorpos'));
      if (
        !stopped &&
        pointer &&
        pointer.x >= screen.x &&
        pointer.y >= screen.y &&
        pointer.x < screen.x + screen.width &&
        pointer.y < screen.y + screen.height &&
        (pointer.x !== lastX || pointer.y !== lastY)
      ) {
        lastX = pointer.x;
        lastY = pointer.y;
        onMove(pointer.x, pointer.y);
      }
    } catch (error) {
      if (!reportedError) {
        reportedError = true;
        onError?.(error instanceof Error ? error : new Error(String(error)));
      }
    }
    if (!stopped) {
      timer = setTimeout(poll, Math.max(0, intervalMs - (Date.now() - startedAt)));
    }
  };
  void poll();

  return {
    setIntervalMs: (next) => {
      intervalMs = next;
    },
    stop: () => {
      stopped = true;
      if (timer) {
        clearTimeout(timer);
        timer = null;
      }
    },
  };
}
