// The shot on the picked row, sorted by order so the row index matches
// the table: its beat fields for the markdown, and its frame and clip
// file refs for the native previews. Also emits the same flattened shot
// as selected for status, captions and dispatches. Out-of-range picks
// nothing. Clips are empty for now, so clip is usually absent.
export function run(inputs) {
  const hit = (inputs.select && inputs.select.json.hit) || {};
  const row = hit.row;
  if (typeof row !== "number") {
    return {};
  }
  const items = (inputs.items && inputs.items.json.items) || [];
  const sorted = items.slice().sort((a, b) => {
    const ao = a.fields && typeof a.fields.order === "number" ? a.fields.order : 99;
    const bo = b.fields && typeof b.fields.order === "number" ? b.fields.order : 99;
    return ao - bo;
  });
  const item = sorted[row];
  if (!item) {
    return {};
  }
  const f = item.fields || {};
  const flat = {
    order: f.order ?? "",
    duration: f.duration ?? "",
    beat: f.beat ?? "",
    id: item.id,
    key: item.key,
  };
  const out = {
    item: { json: flat },
    selected: { json: flat },
  };
  const frame = part(item, "frame");
  if (frame) {
    out.frame = { json: frame };
  }
  const clip = part(item, "clip");
  if (clip) {
    out.clip = { json: clip };
  }
  return out;
}

function part(item, slot) {
  const p = (item.parts || []).find(
    (q) => q.slot === slot && q.status !== "missing" && q.path
  );
  return p || null;
}
