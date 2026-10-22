export function run(inputs) {
  const items = (inputs.items && inputs.items.json && inputs.items.json.items) || [];
  const rows = items.map((item) => {
    const title = (item.fields && item.fields.title) || item.id;
    const part = (item.parts || []).find((p) => p.slot === "image");
    const file = part ? (part.status === "present" ? "made" : part.status) : "not made yet";
    return { title, file };
  });
  const columns = [
    { key: "title", label: "Title" },
    { key: "file", label: "Image" }
  ];
  return { table: { json: { columns, rows } } };
}
