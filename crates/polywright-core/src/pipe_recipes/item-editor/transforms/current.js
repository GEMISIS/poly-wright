// The chosen item: its fields for the form, its first picture, clip and
// sound for the players, and a table of all its files.
export function run(inputs) {
  const items = inputs.items.json.items || [];
  const item = items.find((candidate) => candidate.key === inputs.key.json);
  if (!item) {
    return {};
  }
  const out = {
    item: { json: item },
    fields: { json: item.fields },
    parts: { json: table(item) },
  };
  for (const [port, family] of [["picture", "image/"], ["clip", "video/"], ["sound", "audio/"]]) {
    const part = item.parts.find((candidate) => candidate.mime.startsWith(family));
    if (part) {
      out[port] = { json: part };
    }
  }
  return out;
}

function table(item) {
  const columns = [
    { key: "slot", label: "Slot" },
    { key: "path", label: "File" },
    { key: "mime", label: "Type" },
    { key: "status", label: "Status" },
  ];
  const rows = item.parts.map((part) => ({
    slot: part.slot,
    path: part.path,
    mime: part.mime,
    status: part.status,
  }));
  return { columns, rows };
}
