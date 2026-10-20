// Reads `cdk deploy --progress events` output a batch of lines at a time
// and reports how many of the stack's resources are done.
//
//   MyStack | 2/4 | 10:00:09 | CREATE_COMPLETE | AWS::S3::Bucket | Site
export function onLines(lines, emit, state) {
  for (const line of lines) {
    const match = /\|\s*(\d+)\/(\d+)\s*\|/.exec(line);
    if (match) {
      state.done = Number(match[1]);
      state.total = Number(match[2]);
    }
  }
  if (state.total) {
    emit("progress", {
      json: {
        value: Math.min(1, state.done / state.total),
        label: `${state.done} of ${state.total} resources`,
      },
    });
  }
}
