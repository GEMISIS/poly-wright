// The open item's files: its first picture, clip and sound for the
// players, and a table of all its files. Nothing open, nothing shown. The
// selection builtin says which item is open; its fields go to the form as
// its subject.
export function run(inputs) {
  const item = inputs.item && inputs.item.json;
  if (!item) {
    return {};
  }
  const out = { parts: { json: table(item) } };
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
