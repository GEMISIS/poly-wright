// Tests for todo.js, with Node's built-in runner: `node --test`.
import assert from "node:assert/strict";
import { test } from "node:test";

import {
  MAX_TEXT_LENGTH,
  add,
  deserialize,
  isTodo,
  newId,
  remove,
  serialize,
  summary,
  toggle,
} from "./todo.js";

const milk = { id: "a", text: "Buy milk", done: false };
const bread = { id: "b", text: "Bake bread", done: true };

test("add appends an unfinished, trimmed todo", () => {
  assert.deepEqual(add([milk], "  Walk the dog \n", "c"), [
    milk,
    { id: "c", text: "Walk the dog", done: false },
  ]);
});

test("add ignores blank text and cuts long text", () => {
  const todos = [milk];
  assert.equal(add(todos, "   ", "c"), todos);
  const long = add([], "x".repeat(MAX_TEXT_LENGTH + 10), "c");
  assert.equal(long[0].text.length, MAX_TEXT_LENGTH);
});

test("add never changes the list it was given", () => {
  const todos = [milk];
  add(todos, "Walk the dog", "c");
  assert.deepEqual(todos, [milk]);
});

test("toggle flips only the todo it names", () => {
  assert.deepEqual(toggle([milk, bread], "a"), [{ ...milk, done: true }, bread]);
  assert.deepEqual(toggle([milk, bread], "b"), [milk, { ...bread, done: false }]);
  assert.deepEqual(toggle([milk], "missing"), [milk]);
});

test("remove drops only the todo it names", () => {
  assert.deepEqual(remove([milk, bread], "a"), [bread]);
  assert.deepEqual(remove([milk], "missing"), [milk]);
});

test("serialize and deserialize round-trip a list", () => {
  assert.deepEqual(deserialize(serialize([milk, bread])), [milk, bread]);
});

test("deserialize reads anything else as an empty list", () => {
  for (const text of [null, "", "not json", "{}", "42"]) {
    assert.deepEqual(deserialize(text), [], String(text));
  }
});

test("deserialize drops malformed entries", () => {
  const stored = JSON.stringify([milk, { id: 1, text: "x", done: false }, null, "y"]);
  assert.deepEqual(deserialize(stored), [milk]);
});

test("isTodo checks every field", () => {
  assert.equal(isTodo(milk), true);
  assert.equal(isTodo({ id: "a", text: "x" }), false);
  assert.equal(isTodo(undefined), false);
});

test("summary counts what is left", () => {
  assert.equal(summary([]), "Nothing to do yet.");
  assert.equal(summary([milk, bread]), "1 of 2 left");
});

test("newId joins the time and a random suffix", () => {
  assert.equal(newId(35, () => 0.5), "z" + (0.5).toString(36).slice(2, 8));
  assert.notEqual(newId(), newId(Date.now(), () => 0.25));
});
