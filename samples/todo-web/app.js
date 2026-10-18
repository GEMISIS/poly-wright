// The page: draws the list and saves it in localStorage. The list's logic
// lives in todo.js, which has its own tests.
import { add, deserialize, newId, remove, serialize, summary, toggle } from "./todo.js";

const STORAGE_KEY = "polywright.todo-web.todos";

const form = document.getElementById("new-todo");
const input = document.getElementById("new-todo-text");
const list = document.getElementById("todo-list");
const count = document.getElementById("todo-count");

let todos = load();

function load() {
  try {
    return deserialize(localStorage.getItem(STORAGE_KEY));
  } catch {
    // Storage can be blocked; start empty for this visit.
    return [];
  }
}

function save() {
  try {
    localStorage.setItem(STORAGE_KEY, serialize(todos));
  } catch {
    // Storage can be full or blocked; the list still works for this visit.
  }
}

function commit(next) {
  todos = next;
  save();
  render();
}

function renderItem(todo) {
  const item = document.createElement("li");
  item.className = todo.done ? "todo done" : "todo";

  const checkbox = document.createElement("input");
  checkbox.type = "checkbox";
  checkbox.id = `todo-${todo.id}`;
  checkbox.checked = todo.done;
  checkbox.addEventListener("change", () => {
    commit(toggle(todos, todo.id));
    document.getElementById(checkbox.id)?.focus();
  });

  const label = document.createElement("label");
  label.htmlFor = checkbox.id;
  label.textContent = todo.text;

  const removeButton = document.createElement("button");
  removeButton.type = "button";
  removeButton.className = "delete";
  removeButton.textContent = "Delete";
  removeButton.setAttribute("aria-label", `Delete "${todo.text}"`);
  removeButton.addEventListener("click", () => {
    commit(remove(todos, todo.id));
    input.focus();
  });

  item.append(checkbox, label, removeButton);
  return item;
}

function render() {
  list.replaceChildren(...todos.map(renderItem));
  count.textContent = summary(todos);
}

form.addEventListener("submit", (event) => {
  event.preventDefault();
  const next = add(todos, input.value, newId());
  if (next === todos) return;
  input.value = "";
  commit(next);
});

render();
