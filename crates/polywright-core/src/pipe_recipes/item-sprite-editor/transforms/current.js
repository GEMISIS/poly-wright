// The item being edited, fresh whenever the items change: itself (for
// Regenerate), the part its editor saves (item_part's target), its
// picture for the raster (an empty path when it has none yet, so the
// raster starts blank) and a line saying what is open.
export function run(inputs, config) {
  const key = inputs.key.json;
  const items = inputs.items.json.items || [];
  const item = items.find((candidate) => candidate.key === key);
  if (!item) {
    return {};
  }
  const part = item.parts.find((candidate) => candidate.slot === config.slot);
  const made = part && part.status !== "missing";
  const title = Object.values(item.fields).find((value) => typeof value === "string" && value);
  const what = made
    ? `Editing ${title || item.id}`
    : `${title || item.id} has no picture yet: draw one and Save, or press Regenerate`;
  return {
    item: { json: item },
    target: { json: { key: item.key, slot: config.slot } },
    src: { json: made ? part : { path: "" } },
    title: { text: what },
  };
}
