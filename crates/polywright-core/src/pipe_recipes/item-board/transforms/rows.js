// The items as table rows: each one's id, its first text field as its
// name, and the slots its files fill.
export function run(inputs) {
  const items = inputs.items.json.items || [];
  const rows = items.map((item) => ({
    id: item.id,
    name: name(item),
    files: item.parts.map((part) => part.slot).join(", "),
  }));
  const columns = [
    { key: "id", label: "Id" },
    { key: "name", label: "Name" },
    { key: "files", label: "Files" },
  ];
  return { table: { json: { columns, rows } } };
}

function name(item) {
  const text = Object.values(item.fields).find((value) => typeof value === "string");
  return text || "";
}
