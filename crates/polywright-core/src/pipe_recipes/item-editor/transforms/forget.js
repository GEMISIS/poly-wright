// A click deletes the chosen item (the sink asks first); with nothing
// chosen it deletes nothing.
export function run(inputs) {
  const item = inputs.item && inputs.item.json;
  if (!item || !item.key) {
    return {};
  }
  return { delete: { json: { key: item.key } } };
}
