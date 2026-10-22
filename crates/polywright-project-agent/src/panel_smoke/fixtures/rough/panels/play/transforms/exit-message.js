export function run(inputs) {
  const exit = inputs.exit.json;
  if (!exit || typeof exit !== "object") {
    return { status: { json: { level: "unknown", text: "No result yet" } } };
  }
  if (exit.cancelled) {
    return { status: { json: { level: "pending", text: "Cancelled" } } };
  }
  if (exit.timed_out) {
    return { status: { json: { level: "error", text: "Timed out" } } };
  }
  if (exit.success) {
    return { status: { json: { level: "ok", text: "Succeeded" } } };
  }
  const code = exit.code;
  if (typeof code === "number") {
    return { status: { json: { level: "error", text: `Failed (exit ${code})` } } };
  }
  return { status: { json: { level: "error", text: "Failed" } } };
}
