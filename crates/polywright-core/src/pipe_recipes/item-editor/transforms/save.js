// A submitted form saves its fields to the chosen item; with nothing
// chosen it saves nothing.
export function run(inputs) {
  const item = inputs.item && inputs.item.json;
  if (!item || !item.key) {
    return {};
  }
  return { update: { json: { key: item.key, fields: inputs.fields.json } } };
}
