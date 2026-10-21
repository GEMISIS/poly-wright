// The badge for an editor's dirty flag: unsaved edits, or saved.
export function run(inputs) {
  const dirty = inputs.dirty.json === true;
  const status = dirty
    ? { level: "warn", text: "Unsaved edits" }
    : { level: "ok", text: "Saved" };
  return { status: { json: status } };
}
