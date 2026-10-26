// A click makes a new, empty item for the form to fill in; the kind's
// own required fields, if any, go in its fields here.
export function run() {
  return { create: { json: { fields: {} } } };
}
