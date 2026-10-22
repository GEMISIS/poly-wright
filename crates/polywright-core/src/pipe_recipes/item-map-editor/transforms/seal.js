// Saving writes the map with the tiles its numbers mean (`tile_items`,
// the keys in tile order) beside everything else it holds, so a map's
// tiles stay its own however the pictures change later. With a linked
// picture there is no list to add and the map is saved as it is.
export function run(inputs) {
  const doc = inputs.save.json;
  const order = inputs.order ? inputs.order.json : null;
  if (!doc || typeof doc !== "object" || Array.isArray(doc) || !Array.isArray(order)) {
    return { write: { json: doc } };
  }
  return { write: { json: Object.assign({}, doc, { tile_items: order }) } };
}
