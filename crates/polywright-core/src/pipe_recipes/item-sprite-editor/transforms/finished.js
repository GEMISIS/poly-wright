// The status line once the agent's run ends: what the last run was and how it
// ended, so "Started ..." never outlives the run. Nothing is said while a run
// is going, or before one has ended.
export function run(inputs) {
  const agent = inputs.agent ? inputs.agent.json : null;
  if (!agent || agent.running > 0 || !agent.last) {
    return {};
  }
  const { title, outcome } = agent.last;
  const said = {
    succeeded: `${title} is done: it shows in the list`,
    failed: `${title} failed: press it again to retry`,
    cancelled: `${title} was stopped`,
  };
  return { note: { text: said[outcome] || `${title} ended` } };
}
