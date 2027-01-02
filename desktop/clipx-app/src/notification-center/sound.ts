import { invoke } from "../diagnostics/invoke";
import { loadPrefs } from "../settings/prefs";

let ctx: AudioContext | null = null;

/**
 * The system's notification sound when it can be played; otherwise the app's
 * own two-note chime.
 */
export function playChime(): void {
  // Read each time: the setting is changed from the main window.
  if (!loadPrefs().notificationSounds) return;
  invoke<boolean>("nc_play_sound")
    .then((played) => {
      if (!played) playFallbackChime();
    })
    .catch(playFallbackChime);
}

/** Short two-note chime, generated in the webview. Needs no files or system support. */
function playFallbackChime(): void {
  try {
    const audio = (ctx ??= new AudioContext());
    if (audio.state === "suspended") void audio.resume();
    const t0 = audio.currentTime;
    [660, 880].forEach((freq, i) => {
      const osc = audio.createOscillator();
      const gain = audio.createGain();
      const start = t0 + i * 0.12;
      osc.type = "sine";
      osc.frequency.value = freq;
      gain.gain.setValueAtTime(0.0001, start);
      gain.gain.exponentialRampToValueAtTime(0.18, start + 0.02);
      gain.gain.exponentialRampToValueAtTime(0.0001, start + 0.22);
      osc.connect(gain).connect(audio.destination);
      osc.start(start);
      osc.stop(start + 0.25);
    });
  } catch (error) {
    console.warn("could not play notification sound", error);
  }
}