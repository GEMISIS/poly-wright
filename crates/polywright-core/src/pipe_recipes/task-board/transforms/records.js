// An agent's runs (the agent_status source's value) as the records the
// selection builtin keeps one open of: the runs going, then the ones that
// ended, newest first. Each record's fields are what the board shows: the
// title, how it stands, what changed, where, and anything noted (a problem,
// or work done beyond the agent's focus). A run whose changes were taken
// back says "undone" and shows no changes.
export function run(inputs) {
  const agent = inputs.agent.json || {};
  const going = (agent.tasks || []).map((task) => ({
    key: task.task,
    id: task.task,
    fields: { title: task.title, status: "working", changes: "", areas: "", notes: [], noted: "", summary: "" },
  }));
  const keys = new Set(going.map((task) => task.key));
  const ended = (agent.recent || (agent.last ? [agent.last] : []))
    .filter((run) => !keys.has(run.task))
    .map((run) => {
      const notes = run.notes || [];
      return {
        key: run.task,
        id: run.task,
        fields: {
          title: run.title,
          status: run.undone ? "undone" : run.outcome,
          changes: run.undone ? "" : run.diff || "",
          areas: run.undone ? "" : (run.areas || []).join(", "),
          notes,
          noted: notes.length === 0 ? "" : notes.length === 1 ? "1 note" : `${notes.length} notes`,
          summary: run.summary || "",
        },
      };
    });
  const items = going.concat(ended);
  const done = ended.filter((run) => run.fields.status === "succeeded").length;
  const headline = items.length === 0
    ? "No tasks yet: ask the agent for something and it shows here."
    : `${going.length} working, ${done} done, ${ended.length - done} stopped, failed or undone`;
  return { items: { json: { items } }, headline: { text: headline } };
}
