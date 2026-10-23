// A click asks the agent for the picked item again, its output filling
// that item (target), with the items it links to beside it; with nothing
// picked it asks for nothing.
export function run(inputs) {
  const item = inputs.item && inputs.item.json;
  if (!item || !item.key) {
    return {};
  }
  const items = [item.key];
  for (const ref of Array.isArray(item.refs) ? item.refs : []) {
    if (ref && typeof ref.key === "string" && !items.includes(ref.key)) {
      items.push(ref.key);
    }
  }
  return { request: { json: { items, target: item.key } } };
}
