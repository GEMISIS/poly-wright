// Shot frames available for the cut, from shot items' frame parts.
export function run(inputs) {
  const wrapper = (inputs.items && inputs.items.json) || {};
  const items = wrapper.items || [];
  const sorted = [...items].sort((a, b) => {
    const ao = a.fields && typeof a.fields.order === "number" ? a.fields.order : 99;
    const bo = b.fields && typeof b.fields.order === "number" ? b.fields.order : 99;
    if (ao !== bo) return ao - bo;
    return String(a.id).localeCompare(String(b.id));
  });
  const list = [];
  for (const item of sorted) {
    const frame = (item.parts || []).find((p) => p.slot === "frame" && p.status !== "missing");
    if (!frame || !frame.path) continue;
    let name;
    if (item.id === "shot-1") name = "Shot 1 \u2014 alley peek";
    else if (item.id === "shot-2") name = "Shot 2 \u2014 puddle leap";
    else {
      const beat = (item.fields && item.fields.beat) || item.id;
      name = `Shot ${item.id} \u2014 ${beat}`;
    }
    list.push({ src: frame.path, name, kind: "image", duration: 5 });
  }
  return {
    list: { json: list },
    table: {
      json: {
        columns: [
          { key: "name", label: "Shot", type: "text" },
          { key: "src", label: "File", type: "text" },
          { key: "duration", label: "Secs", type: "number" },
        ],
        rows: list,
      },
    },
  };
}
