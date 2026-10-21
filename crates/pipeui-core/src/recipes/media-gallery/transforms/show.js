// Shows the file in the table row the user picked: a picture in the
// picture tab, a clip in the video tab. With config.action "open", Open
// passes the picked file on as {path}, for the to-open builtin.
const CLIPS = /\.(mp4|webm|mov)$/i;

export function run(inputs, config) {
  if (config && config.action === "open") {
    const picked = inputs.picked && inputs.picked.json;
    return picked && picked.path ? { open: { json: { path: picked.path } } } : {};
  }
  const hit = inputs.select.json.hit || {};
  const file = ((inputs.files && inputs.files.json.files) || [])[hit.row];
  if (!file) {
    return {};
  }
  const ref = { path: file.path };
  const shown = CLIPS.test(file.path)
    ? { clip: { json: ref }, tab: { json: 1 } }
    : { picture: { json: ref }, tab: { json: 0 } };
  return { ...shown, name: { text: file.path }, picked: { json: ref } };
}
