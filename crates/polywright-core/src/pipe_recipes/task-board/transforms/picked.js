// The open task (the selection builtin's) in full as Markdown, and the two
// requests its buttons make: show the task, and show its changes on the
// History page, where they can be undone. With nothing open the buttons
// are disabled.
export function run(inputs) {
  const item = inputs.item && inputs.item.json;
  if (!item || !item.key) {
    return {
      details: { text: "Pick a task to see what it did." },
      disabled: { json: true },
    };
  }
  const f = item.fields || {};
  const lines = [`**${f.title || item.key}**`, `Status: ${f.status}`];
  if (f.summary) {
    lines.push("", f.summary);
  }
  if (f.changes) {
    const where = f.areas ? ` in ${f.areas}` : "";
    lines.push("", `Changed: ${f.changes}${where}`);
  }
  if (f.notes) {
    lines.push("", "Noted:");
    for (const note of f.notes.split(" | ")) {
      lines.push(`- ${note}`);
    }
  }
  return {
    details: { text: lines.join("\n") },
    disabled: { json: false },
    task: { json: { target: "task", id: item.key } },
    changes: { json: { target: "history", id: item.key } },
  };
}
