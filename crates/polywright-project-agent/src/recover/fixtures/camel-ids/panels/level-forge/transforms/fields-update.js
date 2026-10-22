// The level form's submit becomes an item_update for the open level.
export function run(inputs) {
  const submit = inputs.submit.json || {};
  const item = inputs.item ? inputs.item.json : null;
  if (!item || !item.key) return {};
  return { update: { json: { key: item.key, fields: { title: submit.title || "", puzzle: submit.puzzle || "" } } } };
}
