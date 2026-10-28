// pipeui's audio player: one sound (mp3, wav, flac, ogg, aac, m4a, webm),
// driven entirely through its ports, with an optional level meter.
//
// Accepts: src (audio bytes, an address or a file reference), play, pause,
// seek (seconds), volume (0 to 1), muted (true/false), loop (true/false).
// Emits: time (seconds; 4 times a second while playing, and at once on a
// seek), state ("loading", "playing", "paused", "ended", "error"), duration
// (seconds), level (0 to 1, about 10 times a second while playing, with
// meter=1), click (an event with the modifier keys).
// Query: meter=1, autoplay=1.
const params = new URLSearchParams(location.search);
const pipeui = window.pipeui;
const audio = document.getElementById("audio");
const nameLabel = document.getElementById("name");
const timeLabel = document.getElementById("time");
const played = document.getElementById("played");
const meter = document.getElementById("meter");
const levelBar = document.getElementById("level");
const EVENT = "application/vnd.pipeui.event+json";
const metered = params.get("meter") === "1";

audio.autoplay = params.get("autoplay") === "1";
// The analyser reads the samples only of a source it may: ask for CORS.
audio.crossOrigin = "anonymous";
meter.hidden = !metered;

const clock = (seconds) => {
  if (!Number.isFinite(seconds)) return "0:00";
  const whole = Math.floor(seconds);
  return `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, "0")}`;
};
const draw = () => {
  const length = audio.duration;
  timeLabel.textContent = Number.isFinite(length)
    ? `${clock(audio.currentTime)} / ${clock(length)}`
    : clock(audio.currentTime);
  played.style.width = Number.isFinite(length) && length > 0 ? `${(audio.currentTime / length) * 100}%` : "0";
};

let lastTime = 0;
let lastState = "";
const sayTime = (now) => {
  draw();
  const at = performance.now();
  if (!now && at - lastTime < 250) return;
  lastTime = at;
  pipeui.emit("time", Math.round(audio.currentTime * 100) / 100);
};
const sayState = (state) => {
  if (state === lastState) return;
  lastState = state;
  pipeui.emit("state", state);
};

// The level meter: a WebAudio analyser between the element and the output,
// made on the first play (an AudioContext may start only after one).
let analyser = null;
let samples = null;
let lastLevel = -1;
let lastSaid = 0;
const startMeter = () => {
  if (!metered || analyser) return;
  try {
    const context = new AudioContext();
    const source = context.createMediaElementSource(audio);
    analyser = context.createAnalyser();
    analyser.fftSize = 1024;
    samples = new Float32Array(analyser.fftSize);
    source.connect(analyser);
    analyser.connect(context.destination);
    context.resume().catch(() => {});
    requestAnimationFrame(measure);
  } catch (error) {
    console.warn("pipeui audio: no level meter:", error);
    analyser = null;
  }
};
const measure = () => {
  if (!analyser) return;
  requestAnimationFrame(measure);
  analyser.getFloatTimeDomainData(samples);
  let sum = 0;
  for (const sample of samples) sum += sample * sample;
  const level = Math.min(1, Math.sqrt(sum / samples.length) * Math.SQRT2);
  levelBar.style.width = `${level * 100}%`;
  meter.setAttribute("aria-valuenow", level.toFixed(2));
  const at = performance.now();
  if (audio.paused || at - lastSaid < 100 || Math.abs(level - lastLevel) < 0.01) return;
  lastSaid = at;
  lastLevel = level;
  pipeui.emit("level", Math.round(level * 1000) / 1000);
};

let blobUrl = null;
pipeui.on("src", (value, info) => {
  if (blobUrl) URL.revokeObjectURL(blobUrl);
  const url = pipeui.objectUrl(value, info);
  blobUrl = info.encoding === "url" ? null : url;
  nameLabel.textContent = info.name || "Audio";
  sayState("loading");
  audio.src = url;
});
pipeui.on("play", () => {
  startMeter();
  audio.play().catch(() => {});
});
pipeui.on("pause", () => audio.pause());
pipeui.on("seek", (value) => {
  const seconds = Number(value);
  if (Number.isFinite(seconds)) audio.currentTime = Math.max(0, seconds);
});
pipeui.on("volume", (value) => {
  const volume = Number(value);
  if (Number.isFinite(volume)) audio.volume = Math.min(1, Math.max(0, volume));
});
pipeui.on("muted", (value) => (audio.muted = !!value));
pipeui.on("loop", (value) => (audio.loop = !!value));

audio.addEventListener("loadedmetadata", () => {
  if (Number.isFinite(audio.duration)) pipeui.emit("duration", audio.duration);
  sayTime(true);
  sayState(audio.paused ? "paused" : "playing");
});
audio.addEventListener("timeupdate", () => sayTime(false));
audio.addEventListener("seeked", () => sayTime(true));
audio.addEventListener("play", () => {
  startMeter();
  sayState("playing");
});
audio.addEventListener("pause", () => sayState(audio.ended ? "ended" : "paused"));
audio.addEventListener("ended", () => sayState("ended"));
audio.addEventListener("error", () => {
  const why = audio.error ? audio.error.message || `error ${audio.error.code}` : "unknown";
  nameLabel.textContent = `Couldn’t play this audio: ${why}`;
  sayState("error");
});
document.addEventListener("click", (event) => {
  pipeui.emit(
    "click",
    {
      type: "click",
      modifiers: { shift: event.shiftKey, ctrl: event.ctrlKey, alt: event.altKey, meta: event.metaKey },
      value: Math.round(audio.currentTime * 100) / 100,
    },
    EVENT,
  );
});

draw();
pipeui.ready();
