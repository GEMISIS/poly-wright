// When the playing clip ends, the next item becomes the current one, so the
// sequence plays through.
export function run(inputs) {
  if (inputs.state.json !== "ended") {
    return {};
  }
  const order = (inputs.order && inputs.order.json) || [];
  const at = inputs.at && inputs.at.json;
  const index = Math.max(order.findIndex((entry) => entry.key === at), 0);
  const next = order[index + 1];
  if (!next) {
    return {};
  }
  return { at: { json: next.key } };
}
