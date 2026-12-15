import { useEffect, useRef, useState } from "react";
import jsQR from "jsqr";
import { parseWifiQr } from "./wifiQr";

type Props = {
  /** Called once, with the details from a Wi-Fi code. The camera is stopped. */
  onScan: (credentials: { ssid: string; passphrase: string }) => void;
};

type Status = "starting" | "scanning" | "nocamera" | "blocked" | "error";

const MESSAGE: Record<Exclude<Status, "starting" | "scanning">, string> = {
  nocamera:
    "No camera was found on this device, so it can't scan a code. Enter the network name and password instead.",
  blocked:
    "Camera access is blocked. Allow it in your system's camera privacy settings, then open the scanner again.",
  error: "The camera could not be started.",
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

  useEffect(() => {
    onScanRef.current = onScan;
  });

  useEffect(() => {
    let stopped = false;
    let stream: MediaStream | null = null;
    let timer: number | undefined;
    const canvas = document.createElement("canvas");

    const stop = () => {
      stopped = true;
      if (timer !== undefined) window.clearTimeout(timer);
      stream?.getTracks().forEach((track) => track.stop());
    };

    async function start() {
      if (!navigator.mediaDevices?.getUserMedia) {
        setStatus("nocamera");
        return;
      }
      try {
        const devices = await navigator.mediaDevices.enumerateDevices();
        if (!devices.some((d) => d.kind === "videoinput")) {
          setStatus("nocamera");
          return;
        }
        stream = await navigator.mediaDevices.getUserMedia({
          video: true,
          audio: false,
        });
        const video = videoRef.current;
        if (stopped || !video) {
          stream.getTracks().forEach((track) => track.stop());
          return;
        }
        video.srcObject = stream;
        await video.play();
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
        const name = error instanceof DOMException ? error.name : "";
        if (name === "NotAllowedError" || name === "SecurityError") {
          setStatus("blocked");
        } else if (name === "NotFoundError" || name === "OverconstrainedError") {
          setStatus("nocamera");
        } else {
          setStatus("error");
        }
      }
    }

    void start();
    return stop;
  }, []);

  if (status !== "starting" && status !== "scanning") {
    return <p className="guidance-hint">{MESSAGE[status]}</p>;
  }

  return (
    <div className="guidance-scanner">
      <video ref={videoRef} className="guidance-video" muted playsInline />
      <p className="guidance-hint">
        {status === "starting" ? (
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
