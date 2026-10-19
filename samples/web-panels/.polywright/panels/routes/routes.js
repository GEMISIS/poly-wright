// A sample web view: delivery routes from data/routes.json, drawn as SVG in
// the theme's colors. It reads the file through the bridge (a declared
// file), redraws when the theme changes, and asks the Project Agent about
// a route when one is clicked.
const bridge = window.polywright;
const svg = document.getElementById("map");
const legend = document.getElementById("legend");
const status = document.getElementById("status");
const NS = "http://www.w3.org/2000/svg";

const tone = (name) => {
  const vars = bridge.theme().vars;
  return vars[`--pw-${name}`] || vars["--pw-accent"];
};

const element = (name, attributes, parent) => {
  const node = document.createElementNS(NS, name);
  for (const [key, value] of Object.entries(attributes)) node.setAttribute(key, value);
  parent.appendChild(node);
  return node;
};

const draw = (plan) => {
  svg.replaceChildren();
  legend.replaceChildren();
  for (let at = 10; at < 100; at += 10) {
    element("line", { class: "grid", x1: at, y1: 0, x2: at, y2: 100 }, svg);
    element("line", { class: "grid", x1: 0, y1: at, x2: 100, y2: at }, svg);
  }
  const stops = new Map(plan.stops.map((stop) => [stop.id, stop]));
  for (const route of plan.routes) {
    const points = [plan.depot, ...route.stops.map((id) => stops.get(id)), plan.depot];
    const path = element(
      "polyline",
      {
        class: "route",
        stroke: tone(route.tone),
        points: points.map((point) => `${point.x},${point.y}`).join(" "),
      },
      svg,
    );
    path.addEventListener("click", () => {
      bridge.ask(`Which deliveries are on the ${route.name} route?`).catch(() => {});
    });
    const item = document.createElement("li");
    const swatch = document.createElement("i");
    swatch.style.background = tone(route.tone);
    item.append(swatch, route.name);
    legend.appendChild(item);
  }
  for (const stop of plan.stops) {
    element("circle", { class: "stop", cx: stop.x, cy: stop.y, r: 2 }, svg);
    element("text", { x: stop.x + 3, y: stop.y + 1 }, svg).textContent = stop.name;
  }
  element("rect", { class: "depot", x: plan.depot.x - 2.5, y: plan.depot.y - 2.5, width: 5, height: 5, rx: 1 }, svg);
};

bridge
  .readFile("data/routes.json")
  .then((text) => {
    const plan = JSON.parse(text);
    draw(plan);
    bridge.onThemeChange(() => draw(plan));
    status.textContent = "";
    bridge.ready({ renderer: "svg", routes: plan.routes.length });
  })
  .catch((error) => {
    status.textContent = `Couldn’t read the routes: ${error.message}`;
  });
