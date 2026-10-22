// The Next Up checklist jobs, chosen by config.action: add the typed step,
// tick or untick the picked row, clear the done steps, or count what is done.
// Items are {label, done}. Each change returns the whole new list.
export function run(inputs, config) {
  const items = (inputs.items && inputs.items.json) || [];
  switch (config.action) {
    case "add": {
      const text = inputs.text ? inputs.text.text.trim() : "";
      if (!text) {
        return { items: { json: items } };
      }
      return { items: { json: items.concat([{ label: text, done: false }]) } };
    }
    case "tick": {
      const row = inputs.select && inputs.select.json && inputs.select.json.hit ? inputs.select.json.hit.row : undefined;
      if (row === undefined || !items[row]) {
        return { items: { json: items } };
      }
      const next = items.map((item, at) => (at === row ? { ...item, done: !item.done } : item));
      return { items: { json: next } };
    }
    case "clear":
      return { items: { json: items.filter((item) => !item.done) } };
    default: {
      const done = items.filter((item) => item.done).length;
      const status = items.length === 0
        ? { level: "unknown", text: "Nothing yet" }
        : done === items.length
          ? { level: "ok", text: "All done" }
          : { level: "info", text: `${done} of ${items.length} done` };
      return { done: { json: status } };
    }
  }
}
