// Opens {"id":"flight-deals","target":"panel"} when its button is pressed.
export function run(inputs) {
  if (inputs.click === undefined || inputs.click === null) return {};
  return { request: { json: {"id":"flight-deals","target":"panel"} } };
}
