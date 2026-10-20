// PolyWright's video player: what a Video component shows until a native
// player exists. It plays one project video (.mp4, .m4v, .mov, .webm)
// through polywright://project/, with the system's controls unless
// controls=0, an optional poster image, and muted when asked.
//
// Its playback is two-way with the panel: it tells the app where it stands
// (`polywright.media`, about 4 times a second while it plays, and at once on
// a seek, play, pause or trim), and the app tells it what the panel's
// controls changed (`polywright.onControl`): time, playing, in, out, rate,
// muted. `in` and `out` limit playback to the trimmed range; with trim=1,
// handles below the video set them.
const params = new URLSearchParams(location.search);
const file = params.get("file") || "";
const poster = params.get("poster") || "";
const bridge = window.polywright;
const video = document.getElementById("video");
const status = document.getElementById("status");
const trim = document.getElementById("trim");
const range = document.getElementById("range");
const handleIn = document.getElementById("in");
const handleOut = document.getElementById("out");

video.controls = params.get("controls") !== "0";
video.muted = params.get("muted") === "1";
if (poster) video.poster = bridge.fileUrl(poster);
trim.hidden = params.get("trim") !== "1";

// The trimmed range, in seconds; `null` for the start or the end.
let trimIn = null;
let trimOut = null;
const start = () => (trimIn == null ? 0 : trimIn);
const end = () => (trimOut == null ? video.duration || 0 : trimOut);

// Tell the app where playback stands, at most every 250 ms unless `now`.
let lastSaid = 0;
const say = (now) => {
  const at = performance.now();
  if (!now && at - lastSaid < 250) return;
  lastSaid = at;
  bridge.media({
    time: Math.round(video.currentTime * 100) / 100,
    playing: !video.paused,
    in: trimIn,
    out: trimOut,
    duration: Number.isFinite(video.duration) ? video.duration : null,
  });
};

// Keep playback inside the trimmed range.
const keepInside = () => {
  if (trimOut != null && video.currentTime >= trimOut) {
    video.pause();
    video.currentTime = trimOut;
  }
  if (video.currentTime < start()) video.currentTime = start();
};

const drawTrim = () => {
  const length = video.duration || 0;
  if (!length) return;
  const left = (start() / length) * 100;
  const right = (end() / length) * 100;
  handleIn.style.left = `${left}%`;
  handleOut.style.left = `${right}%`;
  range.style.left = `${left}%`;
  range.style.width = `${Math.max(0, right - left)}%`;
};

// What the panel's controls changed.
bridge.onControl((state) => {
  if ("in" in state) trimIn = state.in == null ? null : Number(state.in);
  if ("out" in state) trimOut = state.out == null ? null : Number(state.out);
  if ("rate" in state && Number(state.rate) > 0) video.playbackRate = Number(state.rate);
  if ("muted" in state) video.muted = !!state.muted;
  if ("time" in state && Number.isFinite(Number(state.time))) {
    video.currentTime = Number(state.time);
  }
  keepInside();
  if ("playing" in state) {
    if (state.playing) {
      if (trimOut != null && video.currentTime >= trimOut) video.currentTime = start();
      video.play().catch(() => {});
    } else {
      video.pause();
    }
  }
  drawTrim();
});

// Dragging a trim handle sets that end of the range.
const drag = (handle, set) => {
  handle.addEventListener("pointerdown", (down) => {
    down.preventDefault();
    handle.setPointerCapture(down.pointerId);
    const move = (event) => {
      const box = trim.getBoundingClientRect();
      const share = Math.min(1, Math.max(0, (event.clientX - box.left) / box.width));
      set(Math.round(share * (video.duration || 0) * 100) / 100);
      drawTrim();
      say(false);
    };
    const up = () => {
      handle.removeEventListener("pointermove", move);
      handle.removeEventListener("pointerup", up);
      say(true);
    };
    handle.addEventListener("pointermove", move);
    handle.addEventListener("pointerup", up);
  });
};
drag(handleIn, (at) => (trimIn = Math.min(at, end())));
drag(handleOut, (at) => (trimOut = Math.max(at, start())));

let readySent = false;
video.addEventListener("loadedmetadata", () => {
  status.textContent = "";
  drawTrim();
  say(true);
  if (readySent) return;
  readySent = true;
  bridge.ready({
    file,
    width: video.videoWidth,
    height: video.videoHeight,
    seconds: Number.isFinite(video.duration) ? video.duration : null,
  });
});
video.addEventListener("timeupdate", () => {
  keepInside();
  say(false);
});
for (const name of ["play", "pause", "seeked", "ratechange", "volumechange"]) {
  video.addEventListener(name, () => say(true));
}
video.addEventListener("play", () => {
  if (trimOut != null && video.currentTime >= trimOut) video.currentTime = start();
});
video.addEventListener("error", () => {
  const why = video.error ? video.error.message || `error ${video.error.code}` : "unknown";
  status.textContent = `Couldn’t play ${file}: ${why}`;
});

if (file) {
  video.src = bridge.fileUrl(file);
} else {
  status.textContent = "No video was named.";
}
