// A click asks the agent for the picked item again; with nothing picked
// it asks for nothing.
export function run(inputs) {
  const item = inputs.item && inputs.item.json;
  if (!item || !item.key) {
    return {};
  }
  return { request: { json: { items: [item.key] } } };
}
