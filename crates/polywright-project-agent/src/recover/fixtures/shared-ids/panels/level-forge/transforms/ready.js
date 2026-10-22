// A button that works on the open level: disabled until one is open
// and while its agent isn't ready.
export function run(inputs) {
  const blocked = inputs.blocked ? inputs.blocked.json === true : false;
  const open = Boolean(inputs.item && inputs.item.json && inputs.item.json.key);
  return { disabled: { json: blocked || !open } };
}
