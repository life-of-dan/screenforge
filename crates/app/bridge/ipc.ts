import { invoke } from '@tauri-apps/api/core';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import { pack } from './pack';

// Stands in for electron/lib/ipc-renderer.ts in the Rust app's build: the same four helpers, so
// every module's bridge.ts serves both shells.

export async function call<Result>(channel: string, args: unknown[]): Promise<Result> {
  try {
    return await invoke<Result>('bridge', pack(channel, args));
  } catch (error) {
    throw error instanceof Error ? error : new Error(String(error));
  }
}

export function createInvokeBridge<Args extends unknown[], Result>(channel: string) {
  return (...args: Args): Promise<Result> => call<Result>(channel, args);
}

export function createSendBridge<Args extends unknown[]>(channel: string) {
  return (...args: Args): void => {
    call(channel, args).catch((error: unknown) => console.error(`[${channel}]`, error));
  };
}

export function createSubscription<Payload>(channel: string) {
  return (cb: (payload: Payload) => void) => {
    const listening = getCurrentWebviewWindow().listen<Payload>(channel, (event) =>
      cb(event.payload),
    );
    return () => {
      void listening.then((stop) => stop());
    };
  };
}

export function createVoidSubscription(channel: string) {
  const subscribe = createSubscription<unknown>(channel);
  return (cb: () => void) => subscribe(() => cb());
}
