// The item being edited, fresh whenever the items change: itself, its key
// for the dropdown, the part its edit list is saved as (item_part's
// target), and new empty lanes when it has no edit list yet.
export function run(inputs, config) {
  const key = inputs.key.json;
  const items = inputs.items.json.items || [];
  const item = items.find((candidate) => candidate.key === key);
  if (!item) {
    return {};
  }
  const out = {
    item: { json: item },
    chosen: { json: item.key },
    target: { json: { key: item.key, slot: config.slot } },
  };
  const part = item.parts.find((candidate) => candidate.slot === config.slot);
  if (!part || part.status === "missing") {
    out.fresh = { json: { lanes: config.lanes.map((lane) => ({ ...lane, spans: [] })) } };
  }
  return out;
}
