// What is open, for the line above the raster: the open item (the
// selection builtin's), and whether its picture is made yet.
export function run(inputs, config) {
  const item = inputs.item && inputs.item.json;
  if (!item) {
    return { title: { text: "Pick an entry on the left to edit its picture." } };
  }
  const part = item.parts.find((candidate) => candidate.slot === config.slot);
  const made = part && part.status !== "missing";
  const title = Object.values(item.fields).find((value) => typeof value === "string" && value);
  const what = made
    ? `Editing ${title || item.id}`
    : `${title || item.id} has no picture yet: draw one and Save, or press Regenerate`;
  return { title: { text: what } };
}
