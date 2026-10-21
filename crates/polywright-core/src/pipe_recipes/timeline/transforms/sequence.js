// The items in order: by their `order` field when it is a number, else by
// their place among the items (which come by id), ties by id. Each keeps
// its first clip and sound for the players.
export function run(inputs) {
  const items = (inputs.items.json.items || []).map((item, index) => ({ item, index }));
  items.sort((a, b) => place(a) - place(b) || compare(a.item.id, b.item.id));
  const order = items.map(({ item }) => {
    const entry = { key: item.key, name: name(item) };
    const video = first(item, "video/");
    if (video) {
      entry.video = video;
    }
    const audio = first(item, "audio/");
    if (audio) {
      entry.audio = audio;
    }
    return entry;
  });
  const rows = order.map((entry, index) => {
    const media = entry.video || entry.audio;
    return {
      at: index + 1,
      name: entry.name,
      media: entry.video ? "video" : entry.audio ? "audio" : "",
      seconds: media && media.duration_ms ? String(media.duration_ms / 1000) : "",
    };
  });
  const columns = [
    { key: "at", label: "#" },
    { key: "name", label: "Name" },
    { key: "media", label: "Media" },
    { key: "seconds", label: "Seconds" },
  ];
  return { order: { json: order }, table: { json: { columns, rows } } };
}

function place({ item, index }) {
  return typeof item.fields.order === "number" ? item.fields.order : index;
}

function compare(a, b) {
  return a < b ? -1 : a > b ? 1 : 0;
}

function first(item, family) {
  return item.parts.find((part) => part.mime.startsWith(family));
}

function name(item) {
  const text = Object.values(item.fields).find((value) => typeof value === "string");
  return text || item.id;
}
