// Every sprite as a table row: title, style and readiness.
export function run(inputs) {
  const items = (inputs.items && inputs.items.json && inputs.items.json.items) || [];
  const rows = items.map((item) => {
    const fields = item.fields || {};
    const title =
      typeof fields.title === "string" && fields.title ? fields.title : item.id || "";
    const style = typeof fields.style === "string" ? fields.style : "";
    const status = item.parts && item.parts.length ? "ready" : "planned";
    return { title, style, status };
  });
  const columns = [
    { key: "title", label: "Title" },
    { key: "style", label: "Style" },
    { key: "status", label: "Status" },
  ];
  return { table: { json: { columns, rows } } };
}
