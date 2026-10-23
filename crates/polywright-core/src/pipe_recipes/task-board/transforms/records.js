// An agent's runs (the agent_status source's value) as the records the
// selection builtin keeps one open of: the runs going, then the ones that
// ended, newest first. Each record's fields are what the board shows: the
// title, how it stands, what changed, where, and anything noted (a problem,
// or work done beyond the agent's focus).
export function run(inputs) {
  const agent = inputs.agent.json || {};
  const going = (agent.tasks || []).map((task) => ({
    key: task.task,
    id: task.task,
    fields: { title: task.title, status: "working", changes: "", areas: "", notes: "", summary: "" },
  }));
  const ended = (agent.recent || (agent.last ? [agent.last] : [])).map((run) => ({
    key: run.task,
    id: run.task,
    fields: {
      title: run.title,
      status: run.outcome,
      changes: run.diff || "",
      areas: (run.areas || []).join(", "),
      notes: (run.notes || []).join(" | "),
      summary: run.summary || "",
    },
  }));
  const items = going.concat(ended);
  const done = ended.filter((run) => run.fields.status === "succeeded").length;
  const headline = items.length === 0
    ? "No tasks yet: ask the agent for something and it shows here."
    : `${going.length} working, ${done} done, ${ended.length - done} stopped or failed`;
  return { items: { json: { items } }, headline: { text: headline } };
}
