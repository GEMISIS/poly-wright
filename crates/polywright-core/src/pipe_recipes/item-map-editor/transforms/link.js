// The tileset chosen in the dropdown becomes the open item's tileset
// link, its other links kept; the first choice ("") takes the link away,
// so every picture is a tile. Choosing what it links already does nothing.
export function run(inputs, config) {
  const choice = inputs.choice.json;
  const item = inputs.item ? inputs.item.json : null;
  if (!item || !item.key || typeof choice !== "string") {
    return {};
  }
  const links = item.refs || [];
  const linked = links.find((link) => link.name === config.link);
  if ((linked ? linked.key : "") === choice) {
    return {};
  }
  const refs = links.filter((link) => link.name !== config.link);
  if (choice) {
    refs.push({ name: config.link, key: choice });
  }
  return { update: { json: { key: item.key, refs } } };
}
