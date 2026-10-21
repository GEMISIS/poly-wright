// Asks the agent to redraw only the selected area of the picture; nothing
// is sent while no area is selected.
export function run(inputs, config) {
  const area = inputs.selection ? inputs.selection.json : null;
  if (!area) {
    return {};
  }
  return {
    change: {
      json: {
        request: "Redraw only this area of the picture, keeping every pixel outside it as it is.",
        picture: config.picture,
        area,
      },
    },
  };
}
