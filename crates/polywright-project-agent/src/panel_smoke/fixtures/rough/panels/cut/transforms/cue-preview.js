// Cue to preview still: the first image/video span under the playhead
// becomes a file ref for the image element.
export function run(inputs) {
  const cue = inputs.cue ? inputs.cue.json : null;
  const spans = (cue && cue.spans) || [];
  const visual = spans.find((s) => s.kind === "image" || s.kind === "video" || (s.span && s.span.src));
  const src = visual ? (visual.span ? visual.span.src : visual.src) : null;
  if (!src) {
    // Fall back: spans may carry src directly on the span object.
    const direct = spans.find((s) => s.src);
    if (!direct) return {};
    return { image: { json: { path: direct.src } } };
  }
  return { image: { json: { path: src } } };
}
