// New makes an empty cut, numbered after the others so it reads
// in the table. Works with zero cuts.
export function run(inputs) {
  const wrapper = inputs.items && inputs.items.json ? inputs.items.json : null;
  const count = wrapper && Array.isArray(wrapper.items) ? wrapper.items.length : 0;
  return { create: { json: { fields: { title: `Cut ${count + 1}` } } } };
}
