// New empty lanes for the open item (the selection builtin's) when it has
// no edit list yet; nothing open, nothing to cut.
export function run(inputs, config) {
  const item = inputs.item && inputs.item.json;
  if (!item) {
    return {};
  }
  const part = item.parts.find((candidate) => candidate.slot === config.slot);
  if (!part || part.status === "missing") {
    return { fresh: { json: { lanes: config.lanes.map((lane) => ({ ...lane, spans: [] })) } } };
  }
  return {};
}
