// The media to cut with, as a tree: a folder per kind of file (clips,
// pictures, sounds), one row per file of an item, named after the item.
// A row's id is its file's path, and double-clicking it opens it as a
// span (the tree's open).
const FOLDERS = [
  ["video/", "Clips", "file-media"],
  ["image/", "Pictures", "file-image"],
  ["audio/", "Sounds", "file-media"],
];

export function run(inputs) {
  const items = inputs.items.json.items || [];
  const folders = FOLDERS.map(([family, label, icon]) => {
    const children = [];
    for (const item of items) {
      for (const part of item.parts) {
        if (part.mime.startsWith(family) && part.status !== "missing") {
          children.push({
            id: part.path,
            label: name(item),
            detail: part.slot,
            icon,
            open: { target: "file", path: part.path },
          });
        }
      }
    }
    return { id: label.toLowerCase(), label, children, badge: String(children.length) };
  });
  return { tree: { json: { items: folders.filter((folder) => folder.children.length) } } };
}

function name(item) {
  const text = Object.values(item.fields).find((value) => typeof value === "string" && value);
  return text || item.id;
}
