import { useEffect, useRef, useState } from 'react';

export const CameraPreviewWindow = () => {
  const videoRef = useRef<HTMLVideoElement | null>(null);
  // The Rust app reads the camera itself and has pictures to show.
  const nextPicture = window.screenforge.cameraPicture;
  const [picture, setPicture] = useState<string | null>(null);

  useEffect(() => {
    if (!nextPicture) {
      return;
    }
    let live = true;
    const show = async () => {
      let seen = 0;
      while (live) {
        const next = await nextPicture(seen);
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
  }, [nextPicture]);

  useEffect(() => {
    if (nextPicture) {
      return;
    }
    let stream: MediaStream | null = null;
    let cancelled = false;

    const start = async () => {
      const deviceId = await window.screenforge.getCameraPreviewDeviceId();
      if (cancelled) {
        return;
      }

      stream = await navigator.mediaDevices.getUserMedia({
        video: {
          width: { ideal: 1280 },
          height: { ideal: 720 },
          frameRate: { ideal: 30, max: 30 },
          ...(deviceId ? { deviceId: { exact: deviceId } } : {}),
        },
        audio: false,
      });

      if (cancelled) {
        stream.getTracks().forEach((t) => t.stop());
        return;
      }

      if (videoRef.current) {
        videoRef.current.srcObject = stream;
        videoRef.current.play().catch(() => undefined);
      }
    };

    start().catch(() => undefined);

    return () => {
      cancelled = true;
      stream?.getTracks().forEach((track) => track.stop());
      if (videoRef.current) {
        videoRef.current.srcObject = null;
      }
    };
  }, [nextPicture]);

  useEffect(() => {
    if (nextPicture) {
      return;
    }
    const onPointerDown = (e: PointerEvent) => {
      window.screenforge.writeDiagnosticLog('camera-preview.pointerdown', {
        clientX: e.clientX,
        clientY: e.clientY,
        screenX: window.screenX,
        screenY: window.screenY,
        target: (e.target as Element)?.className ?? null,
      });
    };
    const onPointerMove = (e: PointerEvent) => {
      window.screenforge.writeDiagnosticLog('camera-preview.pointermove', {
        clientX: e.clientX,
        clientY: e.clientY,
        screenX: window.screenX,
        screenY: window.screenY,
      });
    };
    const onMouseDown = (e: MouseEvent) => {
      window.screenforge.writeDiagnosticLog('camera-preview.mousedown', {
        clientX: e.clientX,
        clientY: e.clientY,
        buttons: e.buttons,
      });
    };

    window.addEventListener('pointerdown', onPointerDown);
    window.addEventListener('pointermove', onPointerMove);
    window.addEventListener('mousedown', onMouseDown);
    return () => {
      window.removeEventListener('pointerdown', onPointerDown);
      window.removeEventListener('pointermove', onPointerMove);
      window.removeEventListener('mousedown', onMouseDown);
    };
  }, [nextPicture]);

  return (
    <div
      className="app-drag relative h-screen w-screen overflow-hidden bg-[#0b0b10]/85"
      style={{ borderRadius: 66 }}
    >
      {nextPicture ? (
        picture && (
          <img src={picture} alt="" draggable={false} className="h-full w-full object-cover" />
        )
      ) : (
        <video ref={videoRef} autoPlay muted playsInline className="h-full w-full object-cover" />
      )}
    </div>
  );
};
