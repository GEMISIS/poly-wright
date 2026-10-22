// The item being edited, fresh whenever the items change: itself, the
// part its map is saved as (item_part's target), a new map when it has
// none yet, and its tiles for the grid and the palette: the picture of the
// item its tileset link names, cut into cells, or with no link every
// picture of those items, one per tile, oldest first (so a tile's number
// never changes as more are made); with the choices for the dropdown.
export function run(inputs, config) {
  const key = inputs.key.json;
  const items = inputs.items.json.items || [];
  const item = items.find((candidate) => candidate.key === key);
  if (!item) {
    return {};
  }
  const sheets = ((inputs.sheets && inputs.sheets.json.items) || []).filter(picture);
  const linked = item.refs.find((link) => link.name === config.link);
  const sheet = linked && sheets.find((candidate) => candidate.key === linked.key);
  const choices = [{ value: "", label: config.every }].concat(
    sheets.map((candidate) => ({ value: candidate.key, label: name(candidate) })),
  );
  const out = {
    item: { json: item },
    target: { json: { key: item.key, slot: config.slot } },
    choices: { json: choices },
    sheet: { json: sheet ? sheet.key : "" },
    title: { text: `Editing ${name(item)}` },
  };
  const art = sheet ? picture(sheet) : null;
  if (art) {
    out.tileset = { json: art };
  } else {
    const ordered = sheets.slice().sort(oldest);
    out.tiles = { json: { files: ordered.map((candidate) => ({ path: picture(candidate).path })) } };
  }
  const part = item.parts.find((candidate) => candidate.slot === config.slot);
  if (!part || part.status === "missing") {
    out.fresh = { json: blank(config, art) };
    out.title = { text: `${name(item)} has no map yet: paint one and Save, or press Regenerate` };
  }
  return out;
}

function picture(item) {
  return item.parts.find((part) => part.mime.startsWith("image/") && part.status !== "missing");
}

function name(item) {
  const text = Object.values(item.fields).find((value) => typeof value === "string" && value);
  return text || item.id;
}

// Oldest first, then by key: the order tiles keep.
function oldest(a, b) {
  const made = (a.created || "").localeCompare(b.created || "");
  return made || a.key.localeCompare(b.key);
}

// An empty map of the configured size (the grid fills its layers' tiles
// in), its cells as wide as a tileset picture is across its configured
// number of tiles when that is known.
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
  if (art) {
    map.tileset = art.path;
  }
  return map;
}
