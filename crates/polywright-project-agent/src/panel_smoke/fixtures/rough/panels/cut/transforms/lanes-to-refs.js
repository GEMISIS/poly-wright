// Lanes doc to cut refs: span src shots/<id>-frame.* maps back to
// shot key shot/<id>, deduplicated in timeline order.
export function run(inputs) {
  const doc = inputs.doc ? inputs.doc.json : null;
  const key = inputs.key ? inputs.key.json : null;
  if (!doc || typeof doc !== "object") return {};
  if (typeof key !== "string" || !key) return {};
  const lanes = doc.lanes || [];
  const spans = [];
  for (const lane of lanes) {
    for (const s of lane.spans || []) {
      if (s && s.src) spans.push(s);
    }
  }
  spans.sort((a, b) => (a.start || 0) - (b.start || 0));
  const seen = new Set();
  const shots = [];
  for (const s of spans) {
    const m = String(s.src).match(/(shot-\d+)/);
    if (!m) continue;
    const k = `shot/${m[1]}`;
    if (!seen.has(k)) {
      seen.add(k);
      shots.push(k);
    }
  }
  return { update: { json: { key, refs: { shots } } } };
}
