// Remake asks engine-smith for the level being edited again, its
// output filling that level. Nothing is asked while no level is open.
export function run(inputs) {
  const item = inputs.item ? inputs.item.json : null;
  if (!item || !item.key) return {};
  return { request: { json: { items: [item.key], target: item.key } } };
}
