// New Level asks for a fresh level item with a title to edit.
export function run(inputs) {
  if (!inputs.click) return {};
  return { create: { json: { fields: { title: "New Level", puzzle: "" }, refs: [] } } };
}
