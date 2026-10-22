// Export asks the agent to render the open item's edit list into one
// file; nothing is asked while no item is open.
export function run(inputs) {
  const item = inputs.item ? inputs.item.json : null;
  if (!item || !item.key) {
    return {};
  }
  return { request: { json: { items: [item.key] } } };
}
