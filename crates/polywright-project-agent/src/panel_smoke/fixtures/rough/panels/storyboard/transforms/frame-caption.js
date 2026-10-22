// Frame caption from the already-selected shot only: never a raw table
// hit. Missing or empty selection is the empty state; otherwise it names
// the shot and its order so the caption tracks the shown frame.
export function run(inputs) {
  const sel = inputs.selected && inputs.selected.json;
  if (!sel || (!sel.key && !sel.id)) {
    return { out: { text: "Pick a shot to see its frame." } };
  }
  const key = sel.key || sel.id;
  const order = sel.order ?? "?";
  return { out: { text: "Frame " + key + " — shot " + order } };
}
