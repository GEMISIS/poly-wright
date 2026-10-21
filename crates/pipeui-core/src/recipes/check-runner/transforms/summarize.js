// Turns a check's JSON report into a status, a problems table and the run
// history (the last 30 runs). The report is one of:
//
//   a status   {"level": "warn", "text": "2 broken links"}: shown as is
//   a table    {"columns": [...], "rows": [...]}: each row a problem
//   a list     [{"where": "chapter-2.md:14", "message": "..."}]: each a problem
//
// A tool with a report of its own (Jest's --json, a linter's, a link
// checker's) gets a branch here that maps it onto one of these.
export function run(inputs) {
  const report = inputs.report.json;
  const history = inputs.history ? inputs.history.json : [];

  let status = null;
  let rows = [];
  let columns = [
    { key: "where", label: "Where" },
    { key: "message", label: "Problem" },
  ];
  if (Array.isArray(report)) {
    rows = report;
  } else if (report && Array.isArray(report.rows)) {
    rows = report.rows;
    columns = report.columns || null;
  } else if (report && report.level && report.text) {
    status = report;
  }

  const count = status ? (status.level === "ok" ? 0 : 1) : rows.length;
  if (!status) {
    status = count === 0
      ? { level: "ok", text: "No problems" }
      : { level: "error", text: count === 1 ? "1 problem" : `${count} problems` };
  }
  const last = history.length ? history[history.length - 1].run : "#0";
  const next = history
    .concat([{ run: `#${Number(last.slice(1)) + 1}`, problems: count }])
    .slice(-30);

  const table = columns ? { columns, rows } : { rows };
  return {
    status: { json: status },
    problems: { json: table },
    history: { json: next },
  };
}
