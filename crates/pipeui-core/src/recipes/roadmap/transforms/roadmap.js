// Summarizes roadmap.json: how many milestones are done, the count per
// quarter by status, and the table of every milestone.
const STATUSES = ["planned", "active", "done", "dropped"];

export function run(inputs) {
  const items = inputs.roadmap.json.items || [];
  const live = items.filter((item) => item.status !== "dropped");
  const done = live.filter((item) => item.status === "done").length;

  const quarters = [...new Set(items.map((item) => item.quarter || "Unscheduled"))].sort();
  const series = STATUSES.map((status) => ({
    name: status,
    values: quarters.map(
      (quarter) => items.filter((item) => (item.quarter || "Unscheduled") === quarter && item.status === status).length,
    ),
  }));

  let level = "unknown";
  if (live.length > 0) level = done === live.length ? "ok" : "info";

  return {
    done: { json: { level, text: live.length > 0 ? `${done} of ${live.length} done` : "No milestones" } },
    quarters: { json: { labels: quarters, series } },
    table: {
      json: {
        columns: [
          { key: "title", label: "Milestone" },
          { key: "status", label: "Status", type: "status" },
          { key: "quarter", label: "Quarter" },
          { key: "owner", label: "Owner" },
        ],
        rows: items.map((item) => ({
          title: item.title,
          status: item.status,
          quarter: item.quarter || "",
          owner: item.owner || "",
        })),
      },
    },
  };
}
