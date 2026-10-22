// Lanes doc to ffmpeg concat demuxer text: one file line plus a
// duration line per span, in timeline order.
export function run(inputs) {
  const doc = inputs["lanes-doc"] ? inputs["lanes-doc"].json : null;
  const lanes = (doc && doc.lanes) || [];
  const spans = [];
  for (const lane of lanes) {
    for (const s of lane.spans || []) {
      if (s && s.src) spans.push(s);
    }
  }
  spans.sort((a, b) => (a.start || 0) - (b.start || 0));
  const lines = [];
  for (const s of spans) {
    lines.push(`file '${s.src}'`);
    lines.push(`duration ${typeof s.duration === "number" ? s.duration : 5}`);
  }
  return { text: { text: lines.join("\n") + (lines.length ? "\n" : "") } };
}
