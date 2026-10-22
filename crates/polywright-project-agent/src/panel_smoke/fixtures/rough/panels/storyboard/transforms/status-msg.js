// Status line from the already-selected shot only: never a raw table
// hit. Missing or empty selection is the empty state.
export function run(inputs) {
  const sel = inputs.selected && inputs.selected.json;
  if (!sel || (!sel.key && !sel.id)) {
    return { out: { text: "Pick a shot — press Generate frame to make the first one." } };
  }
  const key = sel.key || sel.id;
  return { out: { text: "Selected " + key } };
}
