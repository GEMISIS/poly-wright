// pipeui's video surface: a video with no controls of its own, driven
// entirely through its ports.
//
// Accepts: src (video bytes, an address or a file reference), play, pause,
// seek (seconds), rate (1 is normal), muted (true/false).
// Emits: time (seconds; 4 times a second while playing, and at once on a
// seek), state ("loading", "playing", "paused", "ended", "error"), duration
// (seconds), click (an event with the modifier keys).
// Query: fit=contain|cover, loop=1, autoplay=1, muted=1.
const params = new URLSearchParams(location.search);
const pipeui = window.pipeui;
const video = document.getElementById("video");
const status = document.getElementById("status");
const EVENT = "application/vnd.pipeui.event+json";

video.controls = false;
video.loop = params.get("loop") === "1";
video.muted = params.get("muted") === "1";
video.autoplay = params.get("autoplay") === "1";
if (params.get("fit") === "cover") video.classList.add("cover");

// Say where playback stands: the time at most 4 times a second unless `now`.
let lastTime = 0;
let lastState = "";
const sayTime = (now) => {
  const at = performance.now();
  if (!now && at - lastTime < 250) return;
  lastTime = at;
  pipeui.emit("time", Math.round(video.currentTime * 100) / 100);
};
const sayState = (state) => {
  if (state === lastState) return;
  lastState = state;
  pipeui.emit("state", state);
};

// The address of the previous blob, released when a new source arrives.
let blobUrl = null;
pipeui.on("src", (value, info) => {
  if (blobUrl) URL.revokeObjectURL(blobUrl);
  const url = pipeui.objectUrl(value, info);
  blobUrl = info.encoding === "url" ? null : url;
  status.textContent = "";
  sayState("loading");
  video.src = url;
});
pipeui.on("play", () => video.play().catch(() => {}));
pipeui.on("pause", () => video.pause());
pipeui.on("seek", (value) => {
  const seconds = Number(value);
  if (Number.isFinite(seconds)) video.currentTime = Math.max(0, seconds);
});
pipeui.on("rate", (value) => {
  const rate = Number(value);
  if (rate > 0) video.playbackRate = rate;
});
pipeui.on("muted", (value) => (video.muted = !!value));

video.addEventListener("loadedmetadata", () => {
  if (Number.isFinite(video.duration)) pipeui.emit("duration", video.duration);
  sayTime(true);
  sayState(video.paused ? "paused" : "playing");
});
video.addEventListener("timeupdate", () => sayTime(false));
video.addEventListener("seeked", () => sayTime(true));
video.addEventListener("play", () => sayState("playing"));
video.addEventListener("pause", () => sayState(video.ended ? "ended" : "paused"));
video.addEventListener("ended", () => sayState("ended"));
video.addEventListener("error", () => {
  const why = video.error ? video.error.message || `error ${video.error.code}` : "unknown";
  status.textContent = `Couldn’t play this video: ${why}`;
  sayState("error");
});
document.addEventListener("click", (event) => {
  pipeui.emit(
    "click",
    {
      type: "click",
      modifiers: { shift: event.shiftKey, ctrl: event.ctrlKey, alt: event.altKey, meta: event.metaKey },
      value: Math.round(video.currentTime * 100) / 100,
    },
    EVENT,
  );
});

pipeui.ready();
