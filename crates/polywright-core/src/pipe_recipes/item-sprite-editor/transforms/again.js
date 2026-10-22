// Regenerate asks the agent for the item being edited again, its output
// filling that item: the whole picture, or with an area selected only
// that area, every pixel outside it kept. Nothing is asked while no item
// is open.
export function run(inputs) {
  const item = inputs.item ? inputs.item.json : null;
  if (!item || !item.key) {
    return {};
  }
  const request = { items: [item.key], target: item.key };
  const area = inputs.selection ? inputs.selection.json : null;
  if (area) {
    const frame = area.frame ? ` of frame ${area.frame + 1}` : "";
    request.prompt =
      `Redraw only the area at x ${area.x}, y ${area.y}, ${area.width} by ${area.height} pixels${frame}, ` +
      "keeping every pixel outside it as it is.";
  }
  return { request: { json: request } };
}
