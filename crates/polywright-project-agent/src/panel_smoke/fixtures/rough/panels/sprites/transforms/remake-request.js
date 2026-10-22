export function run(inputs) {
  const sel = inputs.selected ? inputs.selected.json : null;
  if (!sel || !sel.key) {
    return {};
  }
  return { remake: { json: { items: [sel.key], target: sel.key } } };
}
