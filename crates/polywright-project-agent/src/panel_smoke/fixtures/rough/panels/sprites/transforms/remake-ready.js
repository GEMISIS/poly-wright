export function run(inputs) {
  const blocked = inputs.blocked ? inputs.blocked.json === true : false;
  const open = Boolean(inputs.selected && inputs.selected.json && inputs.selected.json.key);
  return { disabled: { json: blocked || !open } };
}
