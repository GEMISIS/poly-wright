// Add puts the file picked in the media tree on the lanes, after the last
// span of the first lane taking its kind; with nothing picked it says so.
export function run(inputs) {
  const span = inputs.span ? inputs.span.json : null;
  if (!span) {
    return { note: { text: "Pick a clip, picture or sound in Media first." } };
  }
  return { op: { json: { op: "add", src: span.src, name: span.name } } };
}
