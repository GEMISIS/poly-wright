export function run(inputs) {
  const sel = inputs.selected ? inputs.selected.json : null;
  if (!sel || !sel.key) {
    return {};
  }
  const part = (sel.parts || []).find((p) => p.slot === "image");
  const made = part && part.status !== "missing";
  return {
    target: { json: { key: sel.key, slot: "image" } },
    fields: { json: { title: (sel.fields && sel.fields.title) || "" } },
    src: { json: made ? part : { path: "" } }
  };
}
