// A click adds a new entry at the end of the timeline: its order is one
// past the last; the first entry goes first.
export function run(inputs) {
  const order = (inputs.order && inputs.order.json) || [];
  return { create: { json: { fields: { order: order.length } } } };
}
