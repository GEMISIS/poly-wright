export function run(inputs) {
  const dirty = inputs.dirty ? inputs.dirty.json === true : false;
  const status = dirty
    ? { level: "warn", text: "Unsaved edits" }
    : { level: "ok", text: "Saved" };
  return { status: { json: status } };
}
