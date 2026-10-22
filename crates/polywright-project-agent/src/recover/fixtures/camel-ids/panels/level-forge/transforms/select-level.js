// The level on the picked row becomes the one being edited (its key,
// held in state). While the editor has unsaved edits to another level
// the pick waits and says why, so a save never lands on the wrong level.
export function run(inputs) {
  const hit = (inputs.select.json && inputs.select.json.hit) || {};
  const items = (inputs.items && inputs.items.json.items) || [];
  const item = items[hit.row];
  if (!item) return {};
  const held = inputs.held ? inputs.held.json : null;
  const dirty = inputs.dirty ? inputs.dirty.json === true : false;
  if (dirty && held && held !== item.key) {
    return { note: { text: "Save your edits to " + held + " before opening " + item.key + "." } };
  }
  return { key: { json: item.key } };
}
