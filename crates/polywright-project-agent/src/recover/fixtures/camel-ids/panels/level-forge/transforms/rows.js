// The levels as table rows: each one's title and whether its map is made.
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
  const text = Object.values(item.fields || {}).find((v) => typeof v === "string" && v);
  return text || item.id;
}

function state(item, slot) {
  const part = (item.parts || []).find((c) => c.slot === slot);
  if (!part) return "not made yet";
  return part.status === "present" ? "made" : part.status;
}
