export function run(inputs) {
  const s = inputs.sprites ? inputs.sprites.json : null;
  const l = inputs.levels ? inputs.levels.json : null;
  const sItems = s && Array.isArray(s.items) ? s.items : [];
  const lItems = l && Array.isArray(l.items) ? l.items : [];
  const keys = [];
  for (const it of sItems) {
    if (it && typeof it.key === "string") keys.push(it.key);
  }
  for (const it of lItems) {
    if (it && typeof it.key === "string") keys.push(it.key);
  }
  return { dispatch: { json: { items: keys } } };
}
