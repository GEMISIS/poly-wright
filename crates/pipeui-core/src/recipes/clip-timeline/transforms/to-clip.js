// A file opened in the media tree, as a clip for the timeline to add.
export function run(inputs) {
  const open = inputs.open.json;
  if (!open || !open.path) {
    return {};
  }
  return { clip: { json: { src: open.path } } };
}
