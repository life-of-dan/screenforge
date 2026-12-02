import { useEffect, useState } from 'react';

/** What the camera sees. The app reads it and has the pictures. */
export const CameraPreviewWindow = () => {
  const [picture, setPicture] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    const show = async () => {
      let seen = 0;
      while (live) {
        const next = await window.screenforge.cameraPicture(seen);
        if (!next) {
          return;
        }
        seen = next.number;
        setPicture(`data:image/jpeg;base64,${next.jpeg}`);
      }
    };
    show().catch(() => undefined);
    return () => {
      live = false;
    };
  }, []);

  return (
    <div
      className="app-drag relative h-screen w-screen overflow-hidden bg-[#0b0b10]/85"
      style={{ borderRadius: 66 }}
    >
      {picture && (
        <img src={picture} alt="" draggable={false} className="h-full w-full object-cover" />
      )}
    </div>
  );
};
