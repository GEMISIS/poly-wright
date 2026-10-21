// A file opened in the media tree, as an op adding it as a span to the
// lanes (on the first lane of its kind, after that lane's last span).
export function run(inputs) {
  const open = inputs.open.json;
  if (!open || !open.path) {
    return {};
  }
  return { op: { json: { op: "add", src: open.path } } };
}
