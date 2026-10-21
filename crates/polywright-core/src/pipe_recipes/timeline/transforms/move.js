// Moves the current item `config.step` places (-1 earlier, 1 later) by
// swapping its order with its neighbour's: each takes the other's place.
export function run(inputs, config) {
  const order = (inputs.order && inputs.order.json) || [];
  const at = inputs.at && inputs.at.json;
  const here = order.findIndex((entry) => entry.key === at);
  const there = here + ((config && config.step) || 0);
  if (here < 0 || there < 0 || there >= order.length || there === here) {
    return {};
  }
  return {
    a: { json: { key: order[here].key, fields: { order: there } } },
    b: { json: { key: order[there].key, fields: { order: here } } },
  };
}
