// The tiles of every-picture mode, from what the map itself says: its
// `tile_items` lists, in tile order, the keys of the items whose pictures
// its tile numbers mean. Those keep their numbers however the items are
// made, reordered or deleted; an item that is gone, or has no picture
// now, keeps its number as a missing marker (a numbered swatch), and
// items the map doesn't list yet follow, oldest first. A map saved before
// it said so is read oldest first, as it was painted. With a linked
// picture the tiles are cells of it and there is nothing to list.
export function run(inputs) {
  const map = inputs.map.json || {};
  const linked = inputs.sheet ? inputs.sheet.json : "";
  if (linked) {
    return { order: { json: null } };
  }
  const sheets = ((inputs.sheets && inputs.sheets.json.items) || []).filter(picture);
  const saved = Array.isArray(map.tile_items) ? map.tile_items.filter((key) => typeof key === "string") : [];
  const order = saved.slice();
  for (const sheet of sheets.slice().sort(oldest)) {
    if (!order.includes(sheet.key)) {
      order.push(sheet.key);
    }
  }
  const files = order.map((key) => {
    const sheet = sheets.find((candidate) => candidate.key === key);
    return { path: sheet ? picture(sheet).path : `missing/${key}` };
  });
  return { order: { json: order }, tiles: { json: { files } } };
}

function picture(item) {
  return item.parts.find((part) => part.mime.startsWith("image/") && part.status !== "missing");
}

// Oldest first, then by key.
function oldest(a, b) {
  const made = (a.created || "").localeCompare(b.created || "");
  return made || a.key.localeCompare(b.key);
}
