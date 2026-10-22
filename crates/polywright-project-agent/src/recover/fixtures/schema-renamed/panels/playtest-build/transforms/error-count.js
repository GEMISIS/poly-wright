// Counts error lines in the build log and reports the empty state.
// Inputs: log (collected build stdout, text), err (optional stderr, text),
// filter (optional text to match). Outputs: errors (status), empty (text).
export function run(inputs) {
  const logText = inputs.log ? inputs.log.text : "";
  const errText = inputs.err && inputs.err.text ? inputs.err.text : "";
  const combined = [logText, errText].filter((s) => s && s.trim() !== "").join("\n");
  const totalLines = combined === "" ? 0 : combined.split("\n").length;
  const filter = inputs.filter && inputs.filter.text ? inputs.filter.text.trim().toLowerCase() : "";
  let lines = combined === "" ? [] : combined.split("\n");
  if (filter) {
    lines = lines.filter((line) => line.toLowerCase().includes(filter));
  }
  const errCount = lines.filter((line) => /\berror\b/i.test(line) || /\bfailed\b/i.test(line) || /\bfailure\b/i.test(line)).length;
  const errors = errCount === 0
    ? { level: "ok", text: "No errors" }
    : { level: "error", text: `${errCount} error${errCount === 1 ? "" : "s"}` };
  const empty = totalLines === 0
    ? "Not built yet - Build works with zero levels"
    : `${totalLines} log lines`;
  return {
    errors: { json: errors },
    empty: { text: empty }
  };
}
