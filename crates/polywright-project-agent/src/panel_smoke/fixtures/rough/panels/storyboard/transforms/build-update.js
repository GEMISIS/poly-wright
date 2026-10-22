// Save-beat payload from the already-selected shot plus the draft beat
// text: an item_update {key, fields:{beat}}. Nothing picked sends nothing.
export function run(inputs) {
  const sel = inputs.selected && inputs.selected.json;
  if (!sel || !sel.key) {
    return {};
  }
  let draft = "";
  if (inputs.draft) {
    if (typeof inputs.draft.text === "string") {
      draft = inputs.draft.text;
    } else if (typeof inputs.draft.json === "string") {
      draft = inputs.draft.json;
    } else if (inputs.draft.json != null) {
      draft = String(inputs.draft.json);
    }
  }
  return { out: { json: { key: sel.key, fields: { beat: draft } } } };
}
