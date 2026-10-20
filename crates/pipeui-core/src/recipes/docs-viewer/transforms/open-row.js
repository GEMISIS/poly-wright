// Opens the doc file in the table row the user picked.
export function run(inputs) {
  const hit = inputs.select.json.hit || {};
  const files = (inputs.files && inputs.files.json.files) || [];
  const file = files[hit.row];
  if (!file) {
    return {};
  }
  return { open: { json: { target: "file", path: file.path } } };
}
