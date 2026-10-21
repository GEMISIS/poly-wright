// Merge the tweak form's title/style with the picked sprite's key
// into an item_update request.
export function run(inputs) {
  const submit = inputs.submit && inputs.submit.json;
  const item = inputs.item && inputs.item.json;
  if (!submit || !item || !item.key) return {};
  const fields = {};
  if (typeof submit.title === "string") fields.title = submit.title;
  if (typeof submit.style === "string") fields.style = submit.style;
  return { update: { json: { key: item.key, fields } } };
}
