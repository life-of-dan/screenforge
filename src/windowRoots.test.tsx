import { isValidElement } from 'react';
import { describe, expect, it, vi } from 'vitest';

// Each window module records when it is loaded: a window must load only its own.
const loaded = vi.hoisted(() => new Set<string>());
const stub = (name: string) => {
  loaded.add(name);
  const Component = () => null;
  Component.displayName = name;
  return Component;
};

vi.mock('./app', () => ({ default: stub('App') }));
vi.mock('./components/FloatingToolbar', () => ({ FloatingToolbar: stub('FloatingToolbar') }));
vi.mock('./components/Teleprompter/Teleprompter', () => ({ Teleprompter: stub('Teleprompter') }));
vi.mock('./components/WidgetLibrary/_components/SceneOverlay', () => ({
  SceneOverlayWindow: stub('SceneOverlayWindow'),
}));
vi.mock('./components/CameraPreview/CameraPreviewWindow', () => ({
  CameraPreviewWindow: stub('CameraPreviewWindow'),
}));
vi.mock('./components/AreaSelector/AreaSelector', () => ({ AreaSelector: stub('AreaSelector') }));
vi.mock('./components/Onboarding/OnboardingWindow', () => ({
  OnboardingWindow: stub('OnboardingWindow'),
}));
vi.mock('./components/DisplayPicker/DisplayPicker', () => ({
  DisplayPicker: stub('DisplayPicker'),
}));

const { loadWindowRoot } = await import('./windowRoots');

const componentName = (node: unknown) =>
  isValidElement(node) ? (node.type as { displayName?: string }).displayName : undefined;

describe('window roots', () => {
  it('has onboarding ready without loading anything else', async () => {
    // Shown as soon as the page loads, before any other chunk could arrive.
    expect(componentName(await loadWindowRoot('onboarding'))).toBe('OnboardingWindow');
    expect([...loaded]).toEqual(['OnboardingWindow']);
  });

  it.each([
    ['toolbar', 'FloatingToolbar'],
    ['teleprompter', 'Teleprompter'],
    ['scene-overlay', 'SceneOverlayWindow'],
    ['camera-preview', 'CameraPreviewWindow'],
    ['area-selector', 'AreaSelector'],
    ['display-picker', 'DisplayPicker'],
  ])('#%s loads its own UI, not the editor', async (hash, name) => {
    const node = await loadWindowRoot(hash);
    expect(componentName(node)).toBe(name);
    expect(loaded.has('App')).toBe(false);
  });

  it('#area-selector-screenshot opens the area selector for a screenshot', async () => {
    const node = await loadWindowRoot('area-selector-screenshot');
    expect(componentName(node)).toBe('AreaSelector');
    expect(isValidElement(node) && (node.props as { purpose?: string }).purpose).toBe('screenshot');
  });

  it('opens the editor for the main window', async () => {
    const node = await loadWindowRoot('');
    expect(componentName(node)).toBe('App');
  });
});
