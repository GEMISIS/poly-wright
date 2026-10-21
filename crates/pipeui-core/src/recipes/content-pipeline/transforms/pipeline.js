// The pipeline's three jobs, chosen by config.action:
//
//   view  the items in stage order as a table, a count per stage and a summary
//   pick  the item in the table row the user picked, for the form
//   save  the document with the submitted item in place of the one with its
//         id, or added at the end
export function run(inputs, config) {
  const items = (inputs.doc && inputs.doc.json.items) || [];
  const stages = config.stages || [];
  const ordered = items
    .map((item, at) => ({ item, at }))
    .sort((a, b) => stages.indexOf(a.item.stage) - stages.indexOf(b.item.stage) || a.at - b.at)
    .map(({ item }) => item);

  if (config.action === "pick") {
    const hit = inputs.select.json.hit || {};
    const item = ordered[hit.row];
    return item ? { item: { json: item } } : {};
  }

  if (config.action === "save") {
    const saved = inputs.item.json;
    const at = items.findIndex((item) => item.id === saved.id);
    const next = at >= 0
      ? items.map((item, index) => (index === at ? saved : item))
      : items.concat([saved]);
    return { doc: { json: { ...inputs.doc.json, items: next } } };
  }

  const published = items.filter((item) => item.stage === "published").length;
  return {
    table: {
      json: {
        columns: [
          { key: "title", label: "Title" },
          { key: "stage", label: "Stage" },
          { key: "owner", label: "Owner" },
          { key: "due", label: "Due", type: "date" },
        ],
        rows: ordered,
      },
    },
    stages: {
      json: {
        labels: stages,
        series: [{ name: "items", values: stages.map((stage) => items.filter((item) => item.stage === stage).length) }],
      },
    },
    summary: {
      json: items.length
        ? { level: "info", text: `${published} of ${items.length} published` }
        : { level: "unknown", text: "No items" },
    },
  };
}
