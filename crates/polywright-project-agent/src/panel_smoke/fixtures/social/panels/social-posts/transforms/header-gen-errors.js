export function run(inputs) {
  const a = inputs.image_error;
  const b = inputs.video_error;
  const ta = a && a.text !== undefined ? a.text : (a && a.json !== undefined ? String(a.json) : "");
  const tb = b && b.text !== undefined ? b.text : (b && b.json !== undefined ? String(b.json) : "");
  const parts = [];
  if (ta && ta.trim()) parts.push("Image: " + ta.trim());
  if (tb && tb.trim()) parts.push("Video: " + tb.trim());
  return { out: { text: parts.join("\n") } };
}
