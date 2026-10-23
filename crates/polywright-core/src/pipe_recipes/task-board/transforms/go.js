// A click opens what the open task's request names (the task, or its
// changes); with nothing open it opens nothing.
export function run(inputs) {
  const request = inputs.request && inputs.request.json;
  if (!request) {
    return {};
  }
  return { open: { json: request } };
}
