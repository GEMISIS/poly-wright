// Passes a source change on as a run signal only while "Run on save" is on.
export function run(inputs) {
  if (inputs.watch && inputs.watch.json === true) {
    return { run: { json: { type: "changed", value: inputs.changed.json } } };
  }
  return {};
}
