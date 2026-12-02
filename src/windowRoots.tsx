import type { ReactNode } from 'react';
import { OnboardingWindow } from './components/Onboarding/OnboardingWindow';

/**
 * The UI for each window, by URL hash. Every window is a separate page load of the
 * same bundle, so each one imports only its own code: a toolbar or area-selector
 * window no longer parses and runs the whole editor first.
 *
 * Onboarding stays in the entry chunk: it is small, and shown before any other chunk could arrive.
 */
export async function loadWindowRoot(hash: string): Promise<ReactNode> {
  switch (hash) {
    case 'onboarding':
      return <OnboardingWindow />;
    case 'toolbar': {
      const { FloatingToolbar } = await import('./components/FloatingToolbar');
      return <FloatingToolbar />;
    }
    case 'teleprompter': {
      const { Teleprompter } = await import('./components/Teleprompter/Teleprompter');
      return <Teleprompter />;
    }
    case 'scene-overlay': {
      const { SceneOverlayWindow } =
        await import('./components/WidgetLibrary/_components/SceneOverlay');
      return <SceneOverlayWindow />;
    }
    case 'camera-preview': {
      const { CameraPreviewWindow } =
        await import('./components/CameraPreview/CameraPreviewWindow');
      return <CameraPreviewWindow />;
    }
    case 'display-picker': {
      const { DisplayPicker } = await import('./components/DisplayPicker/DisplayPicker');
      return <DisplayPicker />;
    }
    case 'window-picker': {
      const { WindowPicker } = await import('./components/WindowPicker/WindowPicker');
      return <WindowPicker />;
    }
    case 'area-selector':
    case 'area-selector-screenshot': {
      const { AreaSelector } = await import('./components/AreaSelector/AreaSelector');
      return (
        <AreaSelector purpose={hash === 'area-selector-screenshot' ? 'screenshot' : 'record'} />
      );
    }
    default: {
      const { default: App } = await import('./app');
      return <App />;
    }
  }
}
