// The todo list's logic: no DOM and no storage, so it runs in the browser
// and under Node's built-in test runner (`node --test`) alike.
//
// A todo is `{ id, text, done }`. Every function returns a new list and
// never changes the one it was given.

/** The longest a todo's text may be, in characters. */
export const MAX_TEXT_LENGTH = 200;

/** Whether `value` is a well-formed todo. */
export function isTodo(value) {
  return Boolean(value) && typeof value.id === "string" &&
    typeof value.text === "string" && typeof value.done === "boolean";
}

/**
 * `todos` with a new, unfinished todo for `text` at the end. The text is
 * trimmed and cut to MAX_TEXT_LENGTH; blank text adds nothing.
 */
export function add(todos, text, id) {
  const trimmed = String(text).trim().slice(0, MAX_TEXT_LENGTH);
  if (!trimmed) return todos;
  return [...todos, { id, text: trimmed, done: false }];
}

/** `todos` with the todo `id` ticked off, or unticked if it was done. */
export function toggle(todos, id) {
  return todos.map((todo) => todo.id === id ? { ...todo, done: !todo.done } : todo);
}

/** `todos` without the todo `id`. */
export function remove(todos, id) {
  return todos.filter((todo) => todo.id !== id);
}

/** `todos` as text for storage. */
export function serialize(todos) {
  return JSON.stringify(todos);
}

/**
 * The todos stored as `text` by `serialize`. Anything that is not a list of
 * todos, including nothing at all, reads as an empty list, and malformed
 * entries are dropped.
 */
export function deserialize(text) {
  try {
    const saved = JSON.parse(text);
    return Array.isArray(saved) ? saved.filter(isTodo) : [];
  } catch {
    return [];
  }
}

/** The line under the list: how many todos are left. */
export function summary(todos) {
  if (todos.length === 0) return "Nothing to do yet.";
  const left = todos.filter((todo) => !todo.done).length;
  return `${left} of ${todos.length} left`;
}

/** A fresh id, from the time and a random suffix. */
export function newId(now = Date.now(), random = Math.random) {
  return now.toString(36) + random().toString(36).slice(2, 8);
}
