# todo-web

A deliberately small todo list: add a todo, tick it off, delete it. Todos are
kept in the browser's `localStorage`, so they survive a reload.

It is PolyWright's vertical-slice sample: the project PolyWright's agents
change, end to end, to prove the loop works. It stays plain on purpose. There
is no build step and there are no dependencies:

| File | What it is |
|---|---|
| `index.html`, `styles.css` | The page |
| `todo.js` | The list's logic as an ES module: `add`, `toggle`, `remove`, `serialize`, `deserialize`, `summary`. No DOM, no storage |
| `app.js` | Draws the list with `todo.js` and saves it in `localStorage` |
| `todo.test.js` | Tests for `todo.js`, on Node's built-in test runner |
| `package.json` | Marks the `.js` files as ES modules for Node, and names the tests as `main` (see below); it installs nothing |

## Test it

With Node 18 or later, from this folder:

```sh
node --test
```

`npm test` does the same. From the repository root, run
`node --test samples/todo-web`: Node 20 searches the folder for tests, and
Node 22 and later, which load a folder argument as a module, find
`todo.test.js` through `package.json`'s `main`.

## View it

Browsers load ES modules only over HTTP, not from a `file://` URL, so serve the
folder with any static file server and open the address it prints:

```sh
python3 -m http.server 8000   # then open http://localhost:8000
```

## Use it with PolyWright

From the repository root:

```sh
# A fresh copy in a temp folder, as its own git repository
cargo xtask demo

# Print a summary of the folder without opening a window
cargo run -p polywright -- info samples/todo-web --json

# Open it in the PolyWright shell, or talk to the Project Agent in the terminal
cargo run -p polywright -- open samples/todo-web
cargo run -p polywright -- chat samples/todo-web
```

Work on a copy from `cargo xtask demo` rather than on this folder: the agents
change files, and the copy keeps the repository's sample pristine. Opening a
folder is read-only; PolyWright does not create `.polywright/` until you agree
to it.
