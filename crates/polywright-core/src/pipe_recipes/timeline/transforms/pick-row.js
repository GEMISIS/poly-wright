// The item on the row the user picked becomes the current one.
export function run(inputs) {
  const hit = inputs.select.json.hit || {};
  const order = (inputs.order && inputs.order.json) || [];
  const entry = order[hit.row];
  if (!entry) {
    return {};
  }
  return { at: { json: entry.key } };
}
