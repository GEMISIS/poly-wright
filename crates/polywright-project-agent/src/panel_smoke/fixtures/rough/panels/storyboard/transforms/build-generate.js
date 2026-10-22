// Generate payload from the already-selected shot: the selected key as
// items, or an empty request when nothing is picked so the first frame
// can still be made with zero items.
export function run(inputs) {
  const sel = inputs.selected && inputs.selected.json;
  if (sel && sel.key) {
    return { out: { json: { items: [sel.key] } } };
  }
  return { out: { json: {} } };
}
