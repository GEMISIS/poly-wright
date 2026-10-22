// The item chosen in the dropdown becomes the one being edited (its key,
// held in state). While the lanes have unsaved edits to another item the
// choice waits: the dropdown goes back to the open one, and says why.
export function run(inputs) {
  const choice = inputs.choice.json;
  if (typeof choice !== "string" || !choice) {
    return {};
  }
  const held = inputs.held ? inputs.held.json : null;
  const dirty = inputs.dirty ? inputs.dirty.json === true : false;
  if (dirty && held && held !== choice) {
    return {
      back: { json: held },
      note: { text: `Save your edits to ${held} before opening ${choice}.` },
    };
  }
  return { key: { json: choice } };
}
