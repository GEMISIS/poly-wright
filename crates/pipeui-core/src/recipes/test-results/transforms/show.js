// The latest results (kept between sessions) as a status, a count line and
// a table of the failures. Before the first run, the panel says so.
export function run(inputs) {
  const latest = inputs.latest.json;
  if (!latest) {
    return {
      status: { json: { level: "unknown", text: "Not run" } },
      summary: { text: "Run the tests to see their results here." },
      failures: { json: { columns: columns(), rows: [] } },
    };
  }
  const { passed, failed, ignored } = latest;
  const status = failed > 0
    ? { level: "error", text: failed === 1 ? "1 failed" : `${failed} failed` }
    : passed === 0
      ? { level: "warn", text: "No tests ran" }
      : { level: "ok", text: `All ${passed} passed` };
  return {
    status: { json: status },
    summary: { text: `${passed} passed, ${failed} failed, ${ignored} ignored` },
    failures: { json: { columns: columns(), rows: latest.failures || [] } },
  };
}

function columns() {
  return [
    { key: "name", label: "Test" },
    { key: "message", label: "Failure" },
  ];
}
