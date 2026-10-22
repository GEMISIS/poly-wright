// Options for the Cast, Tileset and Audio pickers from the sprite,
// tileset and track items: each a {value, label} list with a leading
// empty choice. Chapters are accepted so the panel keeps them current.
export function run(inputs) {
  const sprites = ((inputs.sprites && inputs.sprites.json.items) || []);
  const tilesets = ((inputs.tilesets && inputs.tilesets.json.items) || []);
  const tracks = ((inputs.tracks && inputs.tracks.json.items) || []);
  return {
    castoptions: { json: [{ value: "", label: "No cast link" }].concat(sprites.map((i) => ({ value: i.key, label: label(i) }))) },
    tilesoptions: { json: [{ value: "", label: "No tileset" }].concat(tilesets.map((i) => ({ value: i.key, label: label(i) }))) },
    audiooptions: { json: [{ value: "", label: "No audio link" }].concat(tracks.map((i) => ({ value: i.key, label: label(i) }))) },
  };
}

function label(item) {
  const text = Object.values(item.fields || {}).find((v) => typeof v === "string" && v);
  return text || item.id;
}
