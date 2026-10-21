// Reads the publish command's output a batch of lines at a time and
// reports how many of its steps are done, from lines such as
//
//   step 2/4: uploading
export function onLines(lines, emit, state) {
  for (const line of lines) {
    const match = /step\s+(\d+)\/(\d+)(?::\s*(.*))?/i.exec(line);
    if (match) {
      state.done = Number(match[1]);
      state.total = Number(match[2]);
      state.what = match[3] || "";
    }
  }
  if (state.total) {
    const what = state.what ? `: ${state.what}` : "";
    emit("progress", {
      json: {
        value: Math.min(1, state.done / state.total),
        label: `${state.done} of ${state.total}${what}`,
      },
    });
  }
}
