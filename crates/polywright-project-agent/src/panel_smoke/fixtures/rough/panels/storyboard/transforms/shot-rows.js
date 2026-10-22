// The shots as table rows, sorted by order: order, beat, duration,
// and whether the frame and clip slots are filled.
export function run(inputs) {
  const items = (inputs.items && inputs.items.json.items) || [];
  const sorted = items.slice().sort((a, b) => {
    const ao = a.fields && typeof a.fields.order === "number" ? a.fields.order : 99;
    const bo = b.fields && typeof b.fields.order === "number" ? b.fields.order : 99;
    return ao - bo;
  });
  const rows = sorted.map((item) => {
    const f = item.fields || {};
    return {
      order: f.order ?? "",
      beat: f.beat ?? "",
      duration: f.duration ?? "",
      frame: hasPart(item, "frame") ? "present" : "missing",
      clip: hasPart(item, "clip") ? "present" : "empty",
    };
  });
  const columns = [
    { key: "order", label: "Order", type: "number" },
    { key: "beat", label: "Beat", type: "text" },
    { key: "duration", label: "Duration (s)", type: "number" },
    { key: "frame", label: "Frame", type: "text" },
    { key: "clip", label: "Clip", type: "text" },
  ];
  return { table: { json: { columns, rows } } };
}

function hasPart(item, slot) {
  return (item.parts || []).some(
    (p) => p.slot === slot && p.status !== "missing" && p.path
  );
}
