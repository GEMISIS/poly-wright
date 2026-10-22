// Cut rows for the cuts table: one row per cut item.
export function run(inputs) {
  const wrapper = (inputs.items && inputs.items.json) || {};
  const items = wrapper.items || [];
  const rows = items.map((item) => {
    const title =
      (item.fields && typeof item.fields.title === "string" && item.fields.title) || item.id;
    let shots = 0;
    const refs = item.refs;
    if (refs) {
      if (Array.isArray(refs.shots)) shots = refs.shots.length;
      else if (Array.isArray(refs)) shots = refs.filter((r) => r.name === "shots" || r.kind === "shot").length;
      else if (typeof refs === "object" && Array.isArray(refs.shots)) shots = refs.shots.length;
    }
    return { title, shots };
  });
  return {
    table: {
      json: {
        columns: [
          { key: "title", label: "Title", type: "text" },
          { key: "shots", label: "Shots", type: "number" },
        ],
        rows,
      },
    },
  };
}
