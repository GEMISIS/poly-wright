export function run(inputs) {
  const post = inputs.item?.json;
  const dealsVal = inputs.deals?.json;
  const dealItems = Array.isArray(dealsVal?.items) ? dealsVal.items : [];
  const linkedKey = post?.links?.deal ?? post?.links?.deals ?? post?.refs?.find?.(r => r.name === "deal")?.key ?? post?.fields?.deal ?? null;
  const keys = Array.isArray(linkedKey) ? linkedKey : (linkedKey ? [linkedKey] : []);
  if (!keys.length) {
    return { out: { markdown: "No deal linked yet" } };
  }
  const deal = dealItems.find(d => d.key === keys[0] || d.id === keys[0]);
  if (!deal) {
    return { out: { markdown: "No deal linked yet" } };
  }
  const f = deal.fields || {};
  const lines = [];
  lines.push(`## ${f.title ?? deal.id ?? deal.key}`);
  if (f.destination) lines.push(`Destination: ${f.destination}`);
  if (f.launch_date) lines.push(`Launch date: ${f.launch_date}`);
  if (f.details) lines.push(`\n${f.details}`);
  return { out: { markdown: lines.join("\n") } };
}

// inline tests
if (typeof globalThis.__test === "function") {
  globalThis.__test("absent link renders empty", () => {
    const r = run({ item: { json: { key: "social_post/a", fields: {}, links: {} } }, deals: { json: { items: [] } } });
    if (!r.out.markdown.includes("No deal linked yet")) throw new Error("expected empty text");
  });
  globalThis.__test("linked deal renders verbatim", () => {
    const r = run({
      item: { json: { key: "social_post/a", links: { deal: "flight_deal/b" } } },
      deals: { json: { items: [{ key: "flight_deal/b", id: "b", fields: { title: "Sale", destination: "Paris", launch_date: "2026-01-01", details: "Cheap seats" } }] } }
    });
    for (const s of ["Sale", "Paris", "2026-01-01", "Cheap seats"]) {
      if (!r.out.markdown.includes(s)) throw new Error("missing " + s);
    }
  });
}
