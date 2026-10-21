// The calculator's behaviour, mirrored from CalculatorWindow's slots
// (onDigitClicked, onOperatorClicked, onEqualsClicked, onClearClicked,
// calculate, abortWithError), and the mock's ports:
//
//   in  display  {"display": "0", ...}: the state to show (restored)
//   in  dark     true or false: the app's dark appearance
//   in  edits    {"title", "clear_label", "width"}: the user's edits, shown
//                at once; "Apply to project" asks the agent to make them real
//   in  changed  the UI code changed: this mock may be out of date
//   out widget   an event for each button pressed: {"widget", "display"}
//   out state    the state after each press, to keep
//
// Listeners are attached here with addEventListener: inline onclick=
// attributes never run in a panel's page.

const display = document.getElementById("display");
const state = { display: "0", current: 0, pending: "", waiting: true };

const show = () => {
  display.value = state.display;
};

// QString::number: up to 6 significant digits, no trailing zeros.
const number = (value) => String(Number(value.toPrecision(6)));

const calculate = (right) => {
  switch (state.pending) {
    case "+": return state.current + right;
    case "-": return state.current - right;
    case "*": return state.current * right;
    case "/": return right === 0 ? null : state.current / right;
    default: return right;
  }
};

const abortWithError = () => {
  Object.assign(state, { display: "Error", current: 0, pending: "", waiting: true });
};

const press = (key) => {
  if (/^[0-9]$/.test(key)) {
    if (state.waiting) {
      state.display = key;
      state.waiting = false;
    } else {
      state.display = state.display === "0" ? key : state.display + key;
    }
  } else if (key === "Clear") {
    Object.assign(state, { display: "0", current: 0, pending: "", waiting: true });
  } else if (key === "=") {
    if (!state.pending) return;
    const result = calculate(Number(state.display));
    if (result === null) return abortWithError();
    Object.assign(state, { display: number(result), current: result, pending: "", waiting: true });
  } else {
    const operand = Number(state.display);
    if (state.pending && !state.waiting) {
      const result = calculate(operand);
      if (result === null) return abortWithError();
      Object.assign(state, { display: number(result), current: result });
    } else if (!state.pending) {
      state.current = operand;
    }
    Object.assign(state, { pending: key, waiting: true });
  }
};

document.getElementById("grid").addEventListener("click", (event) => {
  const button = event.target.closest("button[data-key]");
  if (!button) return;
  const key = button.dataset.key;
  press(key);
  show();
  pipeui.emit("widget", { type: "click", hit: { widget: key, display: state.display } });
  pipeui.emit("state", { ...state });
});

pipeui.on("display", (saved) => {
  if (saved && typeof saved.display === "string") Object.assign(state, saved);
  show();
});
pipeui.on("edits", (edits) => {
  if (!edits) return;
  if (typeof edits.title === "string") {
    document.querySelector(".title").textContent = edits.title;
  }
  if (typeof edits.clear_label === "string") {
    document.querySelector('[data-key="Clear"]').textContent = edits.clear_label;
  }
  if (Number.isInteger(edits.width)) {
    document.querySelector(".window").style.width = `${edits.width}px`;
  }
});
pipeui.on("dark", (dark) => {
  document.documentElement.dataset.app = dark ? "dark" : "light";
});
pipeui.on("changed", () => {
  document.getElementById("stale").classList.add("shown");
});
pipeui.ready();
