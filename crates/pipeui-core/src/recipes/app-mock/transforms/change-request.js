// Builds the change request "Apply to project" sends the agent (an agent
// sink with mode change): the edits that differ from the window as drawn,
// each as {from, to}, with the source to change and the mock to redraw.
// Nothing is sent when nothing differs.
export function run(inputs, config) {
  const edits = inputs.edits ? inputs.edits.json : {};
  const drawn = config.drawn || {};
  const differs = {};
  for (const key of Object.keys(edits)) {
    if (edits[key] !== drawn[key]) {
      differs[key] = { from: drawn[key], to: edits[key] };
    }
  }
  if (Object.keys(differs).length === 0) {
    return {};
  }
  return {
    change: {
      json: {
        request: "Change the real window to match the mock's edits, then redraw the mock from the changed code.",
        source: config.source,
        mock: config.mock,
        differs,
      },
    },
  };
}
