// Turns the level file's exists flag into a status badge.
export function run(inputs) {
  const exists = inputs.exists ? inputs.exists.json : false;
  if (exists === true) {
    return { status: { json: { level: "ok", text: "Level present" } } };
  }
  if (exists === false) {
    return { status: { json: { level: "error", text: "Level missing" } } };
  }
  return { status: { json: { level: "unknown", text: "Level unknown" } } };
}
