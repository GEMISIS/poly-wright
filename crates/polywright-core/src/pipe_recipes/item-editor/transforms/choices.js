// One option per item: its key, labelled by its first text field or its
// id.
export function run(inputs) {
  const items = inputs.items.json.items || [];
  const options = items.map((item) => {
    const name = Object.values(item.fields).find((value) => typeof value === "string");
    return { value: item.key, label: name || item.id };
  });
  return { options: { json: options } };
}
