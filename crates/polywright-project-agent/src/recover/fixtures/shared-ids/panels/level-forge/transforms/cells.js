// The tile palette's cell size, from the map's own tile size.
export function run(inputs) {
  const map = inputs.map.json || {};
  const width = map.tile_width || 16;
  const height = map.tile_height || width;
  return { cell: { json: width + "x" + height } };
}
