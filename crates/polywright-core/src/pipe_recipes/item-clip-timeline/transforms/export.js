// Export asks the agent to render the open item's edit list into one
// file, with what the user typed in the description box as how it should
// come out; nothing is asked while no item is open.
export function run(inputs) {
  const item = inputs.item ? inputs.item.json : null;
  if (!item || !item.key) {
    return {};
  }
  const request = { items: [item.key] };
  const typed = inputs.typed && typeof inputs.typed.text === "string" ? inputs.typed.text.trim() : "";
  if (typed) {
    request.prompt = typed;
  }
  return { request: { json: request } };
}
