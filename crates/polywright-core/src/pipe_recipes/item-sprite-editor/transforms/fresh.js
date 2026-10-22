// Generate new asks the agent for a new item, from what the user typed in the
// description box (nothing typed asks for the agent's own idea).
export function run(inputs) {
  const typed = inputs.typed && typeof inputs.typed.text === "string" ? inputs.typed.text.trim() : "";
  return { request: { json: typed ? { prompt: typed } : {} } };
}
