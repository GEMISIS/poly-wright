// One dropdown option per item, by its name (its first text field, else
// its id).
export function run(inputs) {
  const items = inputs.items.json.items || [];
  const options = items.map((item) => {
    const text = Object.values(item.fields).find((value) => typeof value === "string" && value);
    return { value: item.key, label: text || item.id };
  });
  return { options: { json: options } };
}
