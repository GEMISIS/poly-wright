// A file opened in the media tree (a double-click or Enter) is added as a
// span at once, after the last span of the first lane taking its kind.
export function run(inputs) {
  const open = inputs.open.json || {};
  if (!open.path) {
    return {};
  }
  return { op: { json: { op: "add", src: open.path } } };
}
