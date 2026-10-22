// New makes an empty item to cut, named so it reads in the dropdown.
export function run(inputs, config) {
  const count = ((inputs.items && inputs.items.json.items) || []).length;
  return { create: { json: { fields: { [config.field]: `${config.name} ${count + 1}` } } } };
}
