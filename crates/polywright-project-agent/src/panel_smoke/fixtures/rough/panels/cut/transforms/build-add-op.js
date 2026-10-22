// Add puts the media row picked in the Media table on the lanes.
// Fires only on the Add button; the table selection and list are sampled.
export function run(inputs) {
  const list = inputs["media-list"] ? inputs["media-list"].json : null;
  const sel = inputs["media-select"] ? inputs["media-select"].json : null;
  if (!Array.isArray(list) || list.length === 0) return {};
  if (!sel || typeof sel !== "object") return {};
  let row = null;
  const hit = sel.hit;
  if (typeof hit === "number") row = hit;
  else if (hit && typeof hit.row === "number") row = hit.row;
  else if (typeof sel.row === "number") row = sel.row;
  if (row == null || row < 0 || row >= list.length) return {};
  const entry = list[row];
  if (!entry || !entry.src) return {};
  return {
    ops: {
      json: {
        op: "add",
        src: entry.src,
        name: entry.name || entry.src,
        kind: entry.kind || "image",
        duration: typeof entry.duration === "number" ? entry.duration : 5,
      },
    },
  };
}
