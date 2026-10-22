// A file picked in the media tree, as the span Add puts on the lanes: its
// path and its item's name. A picked folder is nothing to add.
export function run(inputs) {
  const event = inputs.select.json || {};
  const row = event.value || {};
  if (row.folder || typeof event.hit !== "string") {
    return { span: { json: null } };
  }
  return { span: { json: { src: event.hit, name: row.label || event.hit } } };
}
