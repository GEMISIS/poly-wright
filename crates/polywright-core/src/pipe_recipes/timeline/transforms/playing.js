// The current item's clip and sound for the players, and where it is in
// the sequence; the first item when none is current.
export function run(inputs) {
  const order = inputs.order.json || [];
  const at = inputs.at && inputs.at.json;
  const index = Math.max(order.findIndex((entry) => entry.key === at), 0);
  const entry = order[index];
  if (!entry) {
    return { now: { text: "Nothing to play" } };
  }
  const out = { now: { text: `${entry.name} (${index + 1} of ${order.length})` } };
  if (entry.video) {
    out.video = { json: entry.video };
  }
  if (entry.audio) {
    out.audio = { json: entry.audio };
  }
  return out;
}
