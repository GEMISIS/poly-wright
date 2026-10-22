// A button that works on the open item: disabled until one is open and
// while its agent isn't ready; its label says what it will ask for.
export function run(inputs, config) {
  const blocked = inputs.blocked ? inputs.blocked.json === true : false;
  const open = Boolean(inputs.item && inputs.item.json && inputs.item.json.key);
  const out = { disabled: { json: blocked || !open } };
  if (config && config.area) {
    const area = inputs.selection ? inputs.selection.json : null;
    out.label = { text: area ? config.area : config.whole };
  }
  return out;
}
