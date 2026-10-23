// Reads a test command's whole output into the latest results:
//
//   {"passed": 12, "failed": 1, "ignored": 0,
//    "failures": [{"name": "parser::empty", "message": "assertion failed"}]}
//
// The output is either that JSON (a project's own summary) or the lines a
// Rust test run prints ("test parser::empty ... FAILED", "test result: ok.
// 12 passed; 0 failed; 1 ignored", and a "---- name stdout ----" block per
// failure). A runner with a format of its own (pytest, Jest, Go) gets a
// branch here that maps it onto the same shape.
export function run(inputs) {
  const text = inputs.report.text;
  const parsed = asJson(text);
  return { latest: { json: parsed || fromLines(text) } };
}

function asJson(text) {
  const trimmed = text.trim();
  if (!trimmed.startsWith("{")) {
    return null;
  }
  try {
    const found = JSON.parse(trimmed);
    return {
      passed: Number(found.passed) || 0,
      failed: Number(found.failed) || 0,
      ignored: Number(found.ignored) || 0,
      failures: Array.isArray(found.failures) ? found.failures : [],
    };
  } catch (_) {
    return null;
  }
}

function fromLines(text) {
  const lines = text.split("\n");
  // The totals the run printed (one line per test binary), else the tests
  // counted line by line.
  const total = { passed: 0, failed: 0, ignored: 0 };
  const counted = { passed: 0, failed: 0, ignored: 0 };
  let summed = false;
  const names = [];
  const messages = {};
  let block = null;
  for (const line of lines) {
    const result = /^test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored/.exec(line);
    if (result) {
      summed = true;
      total.passed += Number(result[1]);
      total.failed += Number(result[2]);
      total.ignored += Number(result[3]);
      continue;
    }
    const one = /^test (.+?) \.\.\. (ok|FAILED|ignored)/.exec(line);
    if (one) {
      if (one[2] === "FAILED") {
        names.push(one[1]);
      }
      const kind = { ok: "passed", FAILED: "failed", ignored: "ignored" }[one[2]];
      counted[kind] += 1;
      continue;
    }
    const start = /^---- (.+) stdout ----$/.exec(line);
    if (start) {
      block = start[1];
      messages[block] = [];
      continue;
    }
    if (block && line.trim() === "") {
      block = null;
    } else if (block) {
      messages[block].push(line.trim());
    }
  }
  // A panic's message is the line after "panicked at ...:" (or, in the older
  // format, the quoted text in "panicked at 'message', file:line"); any
  // other failure's is its first line.
  const said = (name) => {
    const found = messages[name] || [];
    const old = /panicked at '(.*)', /.exec(found[0] || "");
    if (old) {
      return old[1];
    }
    return found.length > 1 && /panicked at/.test(found[0]) ? found[1] : found[0] || "";
  };
  const failures = names.map((name) => ({ name, message: said(name) }));
  const { passed, failed, ignored } = summed ? total : counted;
  return { passed, failed, ignored, failures };
}
