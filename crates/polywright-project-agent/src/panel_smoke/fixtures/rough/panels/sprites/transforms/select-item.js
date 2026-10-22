export function run(inputs) {
  const hit = (inputs.select && inputs.select.json && inputs.select.json.hit) || {};
  const row = hit.row;
  if (typeof row !== "number") {
    return {};
  }
  const items = (inputs.items && inputs.items.json && inputs.items.json.items) || [];
  const item = items[row];
  if (!item) {
    return {};
  }
  return { selected: { json: item } };
}
