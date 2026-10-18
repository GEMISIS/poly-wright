// A minimal todo list: add, toggle and delete, saved in localStorage.
"use strict";

const STORAGE_KEY = "polywright.todo-web.todos";

const form = document.getElementById("new-todo");
const input = document.getElementById("new-todo-text");
const list = document.getElementById("todo-list");
const count = document.getElementById("todo-count");

let todos = load();

function isTodo(value) {
  return value && typeof value.id === "string" && typeof value.text === "string" &&
    typeof value.done === "boolean";
}

function load() {
  try {
    const saved = JSON.parse(localStorage.getItem(STORAGE_KEY));
    return Array.isArray(saved) ? saved.filter(isTodo) : [];
  } catch {
    return [];
  }
}

function save() {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(todos));
  } catch {
    // Storage can be full or blocked; the list still works for this visit.
  }
}

function newId() {
  return Date.now().toString(36) + Math.random().toString(36).slice(2, 8);
}

function commit() {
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
    todo.done = checkbox.checked;
    commit();
    document.getElementById(checkbox.id)?.focus();
  });

  const label = document.createElement("label");
  label.htmlFor = checkbox.id;
  label.textContent = todo.text;

  const remove = document.createElement("button");
  remove.type = "button";
  remove.className = "delete";
  remove.textContent = "Delete";
  remove.setAttribute("aria-label", `Delete "${todo.text}"`);
  remove.addEventListener("click", () => {
    todos = todos.filter((other) => other.id !== todo.id);
    commit();
    input.focus();
  });

  item.append(checkbox, label, remove);
  return item;
}

function render() {
  list.replaceChildren(...todos.map(renderItem));
  const left = todos.filter((todo) => !todo.done).length;
  count.textContent = todos.length === 0
    ? "Nothing to do yet."
    : `${left} of ${todos.length} left`;
}

form.addEventListener("submit", (event) => {
  event.preventDefault();
  const text = input.value.trim();
  if (!text) return;
  todos.push({ id: newId(), text, done: false });
  input.value = "";
  commit();
});

render();
