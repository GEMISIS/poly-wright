export function run(inputs) {
  const sel = inputs.selected ? inputs.selected.json : null;
  const fields = inputs.submit ? inputs.submit.json : null;
  if (!sel || !sel.key) {
    return {};
  }
  if (!fields || typeof fields !== "object") {
    return {};
  }
  return { update: { json: { key: sel.key, fields } } };
}
