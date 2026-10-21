// The item on the row the user picked, with its first picture and clip
// for the preview and its fields as Markdown.
export function run(inputs) {
  const hit = inputs.select.json.hit || {};
  const items = (inputs.items && inputs.items.json.items) || [];
  const item = items[hit.row];
  if (!item) {
    return {};
  }
  const out = { item: { json: item }, details: { text: details(item) } };
  const picture = first(item, "image/");
  if (picture) {
    out.picture = { json: picture };
  }
  const clip = first(item, "video/");
  if (clip) {
    out.clip = { json: clip };
  }
  return out;
}

function first(item, family) {
  return item.parts.find((part) => part.mime.startsWith(family));
}

function details(item) {
  const lines = [`**${item.key}**`, ""];
  for (const [name, value] of Object.entries(item.fields)) {
    const text = typeof value === "string" ? value : JSON.stringify(value);
    lines.push(`- ${name}: ${text}`);
  }
  if (item.provenance && item.provenance.agent) {
    lines.push("", `Made by ${item.provenance.agent}`);
  }
  return lines.join("\n");
}
