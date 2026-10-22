// The level being edited, fresh whenever the items change: itself, the
// part its map is saved as (item_part's target), a new map when it has
// none yet, the picture of the item its tiles link names for the grid
// and palette to cut into cells, the fields for the form, and the linked
// tileset key for the Tileset picker.
export function run(inputs, config) {
  const key = inputs.key.json;
  const items = inputs.items.json.items || [];
  const item = items.find((c) => c.key === key);
  if (!item) return {};
  const sheets = ((inputs.tilesets && inputs.tilesets.json.items) || []).filter(hasPicture);
  const linked = (item.refs || []).find((l) => l.name === config.link);
  const sheet = linked && sheets.find((c) => c.key === linked.key);
  const art = sheet ? picture(sheet) : null;
  const out = {
    item: { json: item },
    target: { json: { key: item.key, slot: config.slot } },
    fields: { json: { title: item.fields.title || "", puzzle: item.fields.puzzle || "" } },
    tiles: { json: sheet ? sheet.key : "" },
    title: { text: "Editing " + name(item) },
  };
  if (art) out.tileset = { json: art };
  const part = (item.parts || []).find((c) => c.slot === config.slot);
  if (!part || part.status === "missing") {
    out.fresh = { json: blank(config, art) };
    out.title = { text: name(item) + " has no map yet: paint one and Save, or press Remake Level" };
  }
  return out;
}

function hasPicture(item) {
  return (item.parts || []).some((p) => (p.mime || "").startsWith("image/") && p.status !== "missing");
}

function picture(item) {
  return item.parts.find((p) => (p.mime || "").startsWith("image/") && p.status !== "missing");
}

function name(item) {
  const text = Object.values(item.fields || {}).find((v) => typeof v === "string" && v);
  return text || item.id;
}

function blank(config, art) {
  const across = config.across || 0;
  const side = art && art.width && across ? Math.floor(art.width / across) : config.tile;
  const layers = config.layers.map((layer) => ({ name: layer }));
  const map = {
    width: config.width,
    height: config.height,
    tile_width: side,
    tile_height: side,
    layers,
    objects: [],
  };
  if (art) map.tileset = art.path;
  return map;
}
