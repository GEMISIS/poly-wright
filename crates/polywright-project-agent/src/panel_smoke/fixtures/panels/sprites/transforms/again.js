// A click asks the sprite-artist for the picked sprite again,
// its output refilling that sprite; with nothing picked it asks for nothing.
export function run(inputs) {
  const item = inputs.item && inputs.item.json;
  if (!item || !item.key) return {};
  return { request: { json: { items: [item.key], target: item.key } } };
}
