// The items as table rows: each one's name (its first text field, else
// its id) and whether its file in the edited slot is made yet.
export function run(inputs, config) {
  const items = inputs.items.json.items || [];
  const rows = items.map((item) => ({
    name: name(item),
    file: state(item, config.slot),
  }));
  const columns = [
    { key: "name", label: "Name" },
    { key: "file", label: config.label },
  ];
  return { table: { json: { columns, rows } } };
}

function name(item) {
  const text = Object.values(item.fields).find((value) => typeof value === "string" && value);
  return text || item.id;
}

function state(item, slot) {
  const part = item.parts.find((candidate) => candidate.slot === slot);
  if (!part) {
    return "not made yet";
  }
  return part.status === "present" ? "made" : part.status;
}
