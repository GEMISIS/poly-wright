// The item on the row the user picked, with its first frames image,
// its files as rows, its fields for the tweak form, and details.
export function run(inputs) {
  const hit = (inputs.select && inputs.select.json && inputs.select.json.hit) || {};
  const items = (inputs.items && inputs.items.json && inputs.items.json.items) || [];
  const item = items[hit.row];
  if (!item) return {};
  const out = { item: { json: item }, details: { text: details(item) } };
  const pic = (item.parts || []).find(
    (p) => typeof p.mime === "string" && p.mime.indexOf("image/") === 0
  );
  if (pic) out.picture = { json: pic };
  out.files = { json: (item.parts || []).map((p) => ({ file: p.path, slot: p.slot, size: p.size })) };
  out.formfields = { json: { title: (item.fields || {}).title || "", style: (item.fields || {}).style || "" } };
  return out;
}

function details(item) {
  const lines = ["**" + item.key + "**", ""];
  const fields = item.fields || {};
  for (const name of Object.keys(fields)) {
    const v = fields[name];
    lines.push("- " + name + ": " + (typeof v === "string" ? v : JSON.stringify(v)));
  }
  if ((item.parts || []).length) {
    lines.push("", "Files:");
    for (const p of item.parts) lines.push("- " + p.path + " (" + p.slot + ")");
  } else {
    lines.push("", "Planned: no frames yet.");
  }
  if (item.provenance && item.provenance.agent) lines.push("", "Made by " + item.provenance.agent);
  return lines.join("\n");
}
