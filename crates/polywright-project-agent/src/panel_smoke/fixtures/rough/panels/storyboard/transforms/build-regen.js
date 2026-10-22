// Regenerate payload from the already-selected shot: items plus target
// so the frame is remade in place. Nothing picked sends nothing, so the
// two buttons never send the same payload.
export function run(inputs) {
  const sel = inputs.selected && inputs.selected.json;
  if (!sel || !sel.key) {
    return {};
  }
  return { out: { json: { items: [sel.key], target: sel.key } } };
}
