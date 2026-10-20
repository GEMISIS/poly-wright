// Turns `aws cloudformation describe-stacks` output into the outputs
// table, a health badge and the summary kept with the config file.
export function run(inputs) {
  const stack = ((inputs.stack.json || {}).Stacks || [])[0];
  if (!stack) {
    return {
      outputs: { json: { rows: [] } },
      health: { json: { level: "unknown", text: "Not deployed" } },
    };
  }
  const status = stack.StackStatus || "UNKNOWN";
  const level = /FAILED|ROLLBACK/.test(status)
    ? "error"
    : /IN_PROGRESS/.test(status)
      ? "pending"
      : /COMPLETE/.test(status)
        ? "ok"
        : "unknown";
  const rows = (stack.Outputs || []).map((output) => ({
    key: output.OutputKey,
    value: output.OutputValue,
    description: output.Description || "",
  }));
  const last = { stack: stack.StackName, status };
  const updated = stack.LastUpdatedTime || stack.CreationTime;
  if (updated) last.updated = updated;
  return {
    outputs: {
      json: {
        columns: [
          { key: "key", label: "Output" },
          { key: "value", label: "Value", type: "code" },
          { key: "description", label: "Description" },
        ],
        rows,
      },
    },
    health: { json: { level, text: status } },
    last: { json: last },
  };
}
