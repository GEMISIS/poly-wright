# todo-web

A deliberately small todo list: add a todo, tick it off, delete it. Todos are
kept in the browser's `localStorage`, so they survive a reload.

It is PolyWright's vertical-slice sample: the project PolyWright's agents will
later change, end to end, to prove the loop works. It stays plain on purpose.
There is no build step and there are no dependencies, just `index.html`,
`styles.css` and `app.js`.

## View it

Open `index.html` in a browser. Nothing else is needed.

## Use it with PolyWright

From the repository root:

```sh
# Print a summary of the folder without opening a window
cargo run -p polywright -- info samples/todo-web --json

# Open it in the PolyWright shell
cargo run -p polywright -- open samples/todo-web
```

Opening a folder is read-only. PolyWright does not create `.polywright/` here
just because it was opened.
