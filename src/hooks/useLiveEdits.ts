import * as React from 'react';
import { answerLiveRequest, type LiveEditor } from 'src/lib/live-edits';
import { useStore } from '../store';

/** Lets another program, such as Claude, edit the open project. Only the Rust app has that. */
export function useLiveEdits(editor: LiveEditor): void {
  const editorRef = React.useRef(editor);
  React.useEffect(() => {
    editorRef.current = editor;
  });

  React.useEffect(() => {
    const live = window.screenforge.liveEdits;
    if (!live) {
      return;
    }
    // One at a time: each sees what the one before it made.
    let last: Promise<void> = Promise.resolve();
    const offRequest = live.onRequest((request) => {
      last = last.then(async () => {
        try {
          live.answer(request.number, await answerLiveRequest(request, editorRef.current, live));
        } catch (error) {
          live.answer(request.number, null, error instanceof Error ? error.message : String(error));
        }
      });
    });
    const offChanged = live.onChanged(() => {
      void window.screenforge.getProjects().then(useStore.getState().setSavedProjects);
    });
    live.ready();
    return () => {
      offRequest();
      offChanged();
    };
  }, []);
}
