// Keeps the regenerate button disabled until an area is selected.
export function run(inputs) {
  return { disabled: { json: !inputs.selection.json } };
}
