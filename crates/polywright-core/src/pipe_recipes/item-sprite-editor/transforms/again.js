// Regenerate asks the agent for the item being edited again, its output
// filling that item: the whole picture, or with an area selected only
// that area, every pixel outside it kept. What the user typed in the
// description box goes first, as what to change. Nothing is asked while no
// item is open.
export function run(inputs) {
  const item = inputs.item ? inputs.item.json : null;
  if (!item || !item.key) {
    return {};
  }
  // The items it links to go with it, so the agent sees what it draws on.
  const items = [item.key];
  for (const ref of Array.isArray(item.refs) ? item.refs : []) {
    if (ref && typeof ref.key === "string" && !items.includes(ref.key)) {
      items.push(ref.key);
    }
  }
  const request = { items, target: item.key };
  const asked = [];
  const typed = inputs.typed && typeof inputs.typed.text === "string" ? inputs.typed.text.trim() : "";
  if (typed) {
    asked.push(typed);
  }
  const area = inputs.selection ? inputs.selection.json : null;
  if (area) {
    const frame = area.frame ? ` of frame ${area.frame + 1}` : "";
    asked.push(
      `Redraw only the area at x ${area.x}, y ${area.y}, ${area.width} by ${area.height} pixels${frame}, ` +
        "keeping every pixel outside it as it is.",
    );
  }
  if (asked.length) {
    request.prompt = asked.join("\n\n");
  }
  return { request: { json: request } };
}
