// The reading.json item in the table row the user picked, as is: its
// {path} goes through the to-open builtin to the open sink.
export function run(inputs) {
  const hit = inputs.select.json.hit || {};
  const item = ((inputs.doc && inputs.doc.json.items) || [])[hit.row];
  return item ? { row: { json: item } } : {};
}
