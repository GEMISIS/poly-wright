// Picks the selected cut row. Never a fixed index: the table's select
// event carries hit {row:n} and the items are sampled.
export function run(inputs) {
  const wrapper = (inputs.items && inputs.items.json) || {};
  const items = wrapper.items || [];
  if (!Array.isArray(items) || items.length === 0) {
    return {};
  }
  const created = inputs.created ? inputs.created.json : null;
  if (created && typeof created === "object" && created.key) {
    const found = items.find((c) => c.key === created.key);
    if (found) return outFor(found);
    return {};
  }
  const sel = inputs.select ? inputs.select.json : null;
  if (!sel || typeof sel !== "object") {
    return {};
  }
  let row = null;
  const hit = sel.hit;
  if (typeof hit === "number") row = hit;
  else if (hit && typeof hit.row === "number") row = hit.row;
  else if (typeof sel.row === "number") row = sel.row;
  if (row == null || row < 0 || row >= items.length) {
    return {};
  }
  return outFor(items[row]);
}

function outFor(item) {
  const out = {
    item: { json: item },
    key: { json: item.key },
    "editlist-target": { json: { key: item.key, slot: "editlist" } },
    refs: { json: item.refs || {} },
  };
  const part = (item.parts || []).find((p) => p.slot === "editlist");
  if (!part || part.status === "missing") {
    out.fresh = { json: { lanes: [{ id: "v1", name: "Video", kind: "any", spans: [] }] } };
  }
  return out;
}
