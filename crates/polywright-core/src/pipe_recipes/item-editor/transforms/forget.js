// A click deletes the open item (the sink asks first, and is held to the
// open item); with nothing open it deletes nothing.
export function run(inputs) {
  const item = inputs.item && inputs.item.json;
  if (!item || !item.key) {
    return {};
  }
  return { delete: { json: { key: item.key } } };
}
