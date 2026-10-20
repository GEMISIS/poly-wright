// The last lines of the log (config.lines, default 500) that contain the
// filter text, and how many lines of the whole log mention an error.
let keep = 500;

export function init(config) {
  if (config && Number.isInteger(config.lines)) keep = config.lines;
}

export function run(inputs) {
  const lines = inputs.log.text.split("\n");
  const filter = inputs.filter ? inputs.filter.text.trim().toLowerCase() : "";
  const shown = filter ? lines.filter((line) => line.toLowerCase().includes(filter)) : lines;
  const errors = lines.filter((line) => /\berror\b/i.test(line)).length;
  return {
    text: { text: shown.slice(-keep).join("\n") },
    errors: {
      json: errors > 0
        ? { level: "error", text: `${errors} error${errors === 1 ? "" : "s"}` }
        : { level: "ok", text: "No errors" },
    },
  };
}
