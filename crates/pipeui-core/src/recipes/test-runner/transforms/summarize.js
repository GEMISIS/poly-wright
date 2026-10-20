// Turns a Jest --json report into a status, a failures table and the run
// history (the last 30 runs).
export function run(inputs) {
  const report = inputs.report.json;
  const history = inputs.history ? inputs.history.json : [];
  const failed = report.numFailedTests || 0;
  const passed = report.numPassedTests || 0;

  const rows = [];
  for (const file of report.testResults || []) {
    for (const test of file.assertionResults || []) {
      if (test.status !== "failed") continue;
      const message = (test.failureMessages || [""])[0].split("\n")[0];
      rows.push({ file: shortPath(file.name || ""), test: test.fullName || test.title, message });
    }
  }

  const status = failed > 0
    ? { level: "error", text: `${failed} failing`, detail: `${passed} passing` }
    : { level: "ok", text: `${failed} failing` };

  const when = new Date(report.startTime || 0).toISOString().slice(0, 16).replace("T", " ");
  const next = history.concat([{ run: when, passed, failed }]).slice(-30);

  return {
    status: { json: status },
    failures: {
      json: {
        columns: [
          { key: "file", label: "File" },
          { key: "test", label: "Test" },
          { key: "message", label: "Message", type: "code" },
        ],
        rows,
      },
    },
    history: { json: next },
  };
}

// The path from its src/ or test/ folder on, for a narrow column.
function shortPath(path) {
  const at = path.search(/\/(src|test|tests)\//);
  return at >= 0 ? path.slice(at + 1) : path;
}
