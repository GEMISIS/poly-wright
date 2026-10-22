// A Cast, Tileset or Audio pick becomes the open level's refs, its
// other refs kept. Choosing what it links already does nothing.
export function run(inputs) {
  const item = inputs.item ? inputs.item.json : null;
  if (!item || !item.key) return {};
  const picks = { cast: str(inputs.cast), tiles: str(inputs.tiles), audio: str(inputs.audio) };
  const links = item.refs || [];
  const refs = links.filter((l) => l.name !== "cast" && l.name !== "tiles" && l.name !== "audio");
  let changed = false;
  for (const name of ["cast", "tiles", "audio"]) {
    const want = picks[name];
    if (want === null) continue;
    const has = links.filter((l) => l.name === name).map((l) => l.key);
    const next = want ? [want] : [];
    if (same(has, next)) continue;
    changed = true;
    for (const k of next) refs.push({ name, key: k });
  }
  if (!changed) return {};
  return { update: { json: { key: item.key, refs } } };
}

function str(port) {
  if (!port) return null;
  const v = port.json;
  return typeof v === "string" ? v : null;
}

function same(a, b) {
  return a.length === b.length && a.every((v, i) => v === b[i]);
}
