// Drives the preview from the lanes' cue, which comes only when the
// playhead enters or leaves a span, jumps, starts or stops: the top video
// or picture span under the playhead in its tab, the first sound beside
// it, each cued to its offset and playing while the lanes play.
export function run(inputs) {
  const cue = inputs.cue.json;
  const spans = cue.spans || [];
  const visual = spans.find((s) => s.kind === "video" || s.kind === "image");
  const sound = spans.find((s) => s.kind === "audio");
  const verb = cue.playing ? "play" : "pause";
  const out = {};
  if (visual && visual.kind === "video") {
    out.video = { json: { path: visual.span.src } };
    out.tab = { json: 0 };
    out.video_seek = { json: visual.offset };
    out["video_" + verb] = { json: null };
  } else {
    out.video_pause = { json: null };
  }
  if (visual && visual.kind === "image") {
    out.still = { json: { path: visual.span.src } };
    out.tab = { json: 1 };
  }
  if (sound) {
    out.sound = { json: { path: sound.span.src } };
    out.sound_seek = { json: sound.offset };
    out["sound_" + verb] = { json: null };
  } else {
    out.sound_pause = { json: null };
  }
  return out;
}
