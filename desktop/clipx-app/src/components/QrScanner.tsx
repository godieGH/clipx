import { useEffect, useRef, useState } from "react";
import jsQR from "jsqr";
import { parseWifiQr } from "./wifiQr";

type Props = {
  /** Called once, with the details from a Wi-Fi code. The camera is stopped. */
  onScan: (credentials: { ssid: string; passphrase: string }) => void;
};

type Status = "starting" | "scanning" | "nocamera" | "blocked" | "error";

type Camera = { id: string; label: string };

/**
 * Windows can list a paired phone ("Link to Windows" / connected camera) or a
 * streaming app as a camera. Opening one of those pops a "Connecting to ..."
 * window and the picture never arrives, so real cameras are tried first.
 */
const VIRTUAL_CAMERA =
  /phone|link to windows|connected camera|virtual|obs|droidcam|iriun|epoccam|snap camera|manycam|xsplit|broadcast|continuity/i;

/** How long a camera gets to show its first picture before the next is tried. */
const FIRST_FRAME_MS = 4000;

const CHOICE_KEY = "clipx.scanner.camera";

const remembered = (): string | null => {
  try {
    return window.localStorage.getItem(CHOICE_KEY);
  } catch {
    return null;
  }
};

const remember = (id: string) => {
  try {
    window.localStorage.setItem(CHOICE_KEY, id);
  } catch {
    /* not worth failing a scan over */
  }
};

class NoPictureError extends Error {}

const MESSAGE: Record<Exclude<Status, "starting" | "scanning">, string> = {
  nocamera:
    "No camera was found on this device, so it can't scan a code. Enter the network name and password instead.",
  blocked:
    "Camera access is blocked. Allow it in your system's camera privacy settings, then open the scanner again.",
  error:
    "The camera could not be started, or it never showed a picture. If a phone is linked to this PC as a camera, pick another camera, or turn that off in Phone Link.",
};

/**
 * Looks for a Wi-Fi join code through the camera. The camera is only on while
 * this component is shown, and it is released as soon as a code is read.
 */
export function QrScanner({ onScan }: Props) {
  const videoRef = useRef<HTMLVideoElement>(null);
  const onScanRef = useRef(onScan);
  const [status, setStatus] = useState<Status>("starting");
  const [notWifi, setNotWifi] = useState(false);
  const [cameras, setCameras] = useState<Camera[]>([]);
  const [activeId, setActiveId] = useState<string>("");
  // Set when the person picks a camera by hand; null means "choose for me".
  const [picked, setPicked] = useState<string | null>(null);

  useEffect(() => {
    onScanRef.current = onScan;
  });

  useEffect(() => {
    let stopped = false;
    let stream: MediaStream | null = null;
    let timer: number | undefined;
    const canvas = document.createElement("canvas");

    const release = () => {
      stream?.getTracks().forEach((track) => track.stop());
      stream = null;
    };

    const stop = () => {
      stopped = true;
      if (timer !== undefined) window.clearTimeout(timer);
      release();
    };

    const listCameras = async (): Promise<Camera[]> => {
      const devices = await navigator.mediaDevices.enumerateDevices();
      return devices
        .filter((d) => d.kind === "videoinput")
        .map((d, i) => ({
          id: d.deviceId,
          label: d.label || `Camera ${i + 1}`,
        }));
    };

    /** Real cameras first, then any phone or virtual ones. */
    const order = (list: Camera[], first: string | null): Camera[] => {
      const rank = (c: Camera) =>
        c.id === first ? 0 : VIRTUAL_CAMERA.test(c.label) ? 2 : 1;
      return [...list].sort((a, b) => rank(a) - rank(b));
    };

    /** Opens one camera and waits for its first picture. */
    const open = async (video: HTMLVideoElement, id: string) => {
      release();
      stream = await navigator.mediaDevices.getUserMedia({
        video: id ? { deviceId: { exact: id } } : true,
        audio: false,
      });
      if (stopped) {
        release();
        return;
      }
      video.srcObject = stream;
      const gotPicture = new Promise<void>((resolve) => {
        const check = () => {
          if (video.readyState >= 2 && video.videoWidth > 0) resolve();
        };
        video.addEventListener("loadeddata", check, { once: true });
        video.addEventListener("playing", check, { once: true });
        check();
      });
      const timeout = new Promise<never>((_, reject) => {
        window.setTimeout(() => reject(new NoPictureError()), FIRST_FRAME_MS);
      });
      void video.play().catch(() => undefined);
      await Promise.race([gotPicture, timeout]);
    };

    async function start() {
      if (!navigator.mediaDevices?.getUserMedia) {
        setStatus("nocamera");
        return;
      }
      try {
        let list = await listCameras();
        if (list.length === 0) {
          setStatus("nocamera");
          return;
        }
        const video = videoRef.current;
        if (!video) return;

        let opened = false;
        let lastError: unknown = null;
        // Labels are blank until the camera has been used once, so a single
        // pass may need to be redone with the real names.
        for (let pass = 0; pass < 2 && !opened && !stopped; pass++) {
          const candidates = order(list, picked ?? remembered());
          for (const camera of candidates) {
            if (stopped) return;
            try {
              await open(video, camera.id);
              opened = !stopped;
              if (opened) {
                setActiveId(camera.id);
                break;
              }
            } catch (error) {
              lastError = error;
              const name = error instanceof DOMException ? error.name : "";
              if (name === "NotAllowedError" || name === "SecurityError") {
                throw error;
              }
              // A hand-picked camera is never swapped for another.
              if (picked) break;
            }
          }
          if (!opened) {
            list = await listCameras();
            setCameras(list);
          }
          if (picked) break;
        }
        if (stopped) return;
        if (!opened) throw lastError ?? new Error("no picture");

        // Now that the names are known, offer a choice of cameras.
        list = await listCameras();
        setCameras(list);
        const track = stream?.getVideoTracks()[0];
        const current = track?.getSettings().deviceId;
        if (current) {
          setActiveId(current);
          // Opened a phone or virtual camera only because the names were
          // hidden? Move to a real one if there is one.
          const label = track?.label ?? "";
          const better = order(list, null).find(
            (c) => !VIRTUAL_CAMERA.test(c.label) && c.id !== current,
          );
          if (!picked && VIRTUAL_CAMERA.test(label) && better) {
            await open(video, better.id);
            setActiveId(better.id);
          }
        }
        setStatus("scanning");

        const look = () => {
          if (stopped) return;
          if (video.readyState >= 2 && video.videoWidth > 0) {
            // A smaller frame is plenty for a QR code and much cheaper.
            const scale = Math.min(1, 640 / video.videoWidth);
            const width = Math.floor(video.videoWidth * scale);
            const height = Math.floor(video.videoHeight * scale);
            canvas.width = width;
            canvas.height = height;
            const context = canvas.getContext("2d", {
              willReadFrequently: true,
            });
            if (context) {
              context.drawImage(video, 0, 0, width, height);
              const frame = context.getImageData(0, 0, width, height);
              const code = jsQR(frame.data, width, height, {
                inversionAttempts: "dontInvert",
              });
              if (code) {
                const credentials = parseWifiQr(code.data);
                if (credentials) {
                  const id = stream
                    ?.getVideoTracks()[0]
                    ?.getSettings().deviceId;
                  if (id) remember(id);
                  stop();
                  onScanRef.current(credentials);
                  return;
                }
                setNotWifi(true);
              }
            }
          }
          timer = window.setTimeout(look, 200);
        };
        look();
      } catch (error) {
        if (stopped) return;
        release();
        const name = error instanceof DOMException ? error.name : "";
        if (name === "NotAllowedError" || name === "SecurityError") {
          setStatus("blocked");
        } else if (
          name === "NotFoundError" ||
          name === "OverconstrainedError"
        ) {
          setStatus("nocamera");
        } else {
          setStatus("error");
        }
      }
    }

    setStatus("starting");
    setNotWifi(false);
    void start();
    return stop;
  }, [picked]);

  const picker =
    cameras.length > 1 ? (
      <select
        className="guidance-camera-select"
        aria-label="Camera"
        value={activeId}
        onChange={(e) => setPicked(e.target.value)}
      >
        {cameras.map((camera) => (
          <option key={camera.id} value={camera.id}>
            {camera.label}
          </option>
        ))}
      </select>
    ) : null;

  const failed = status !== "starting" && status !== "scanning";

  // The video stays mounted so choosing another camera can restart on it.
  return (
    <div className="guidance-scanner">
      <div
        className="guidance-viewfinder"
        style={failed ? { display: "none" } : undefined}
      >
        <video ref={videoRef} className="guidance-video" muted playsInline />
        {status === "scanning" && (
          <div className="guidance-frame" aria-hidden="true">
            <i />
            <i />
            <i />
            <i />
            <span className="guidance-sweep" />
          </div>
        )}
      </div>
      {picker}
      <p className="guidance-hint">
        {failed ? (
          MESSAGE[status as keyof typeof MESSAGE]
        ) : status === "starting" ? (
          <>
            <span className="guidance-spinner" /> Starting the camera…
          </>
        ) : notWifi ? (
          "That code is not for a Wi-Fi network. Keep looking…"
        ) : (
          "Hold the code in front of the camera."
        )}
      </p>
    </div>
  );
}
