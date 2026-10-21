// The checklist's jobs, chosen by config.action: add the typed item, tick
// or untick the picked row, clear the done items, or count what is done.
// Each change returns the whole new list, for the state sink to keep.
export function run(inputs, config) {
  const items = (inputs.items && inputs.items.json) || [];
  switch (config.action) {
    case "add": {
      const text = inputs.text ? inputs.text.text.trim() : "";
      return text ? { items: { json: items.concat([{ text, done: false }]) } } : {};
    }
    case "tick": {
      const row = (inputs.select.json.hit || {}).row;
      if (!items[row]) return {};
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
