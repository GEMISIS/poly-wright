// The Open map file button opens the open level's map file, falling
// back to levels/level01.json while none is open.
export function run(inputs) {
  const item = inputs.item ? inputs.item.json : null;
  const part = item && (item.parts || []).find((p) => p.slot === "map");
  const path = part ? part.path : "levels/level01.json";
  return { open: { json: { target: "file", path } } };
}
