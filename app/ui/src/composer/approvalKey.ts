// A React key for one question. Two questions can have the same call id and the same command (the
// server can reuse an id), so the key follows the question's object, not its text.
const ids = new WeakMap<object, number>();
let next = 1;

export function approvalKey(question: object): string {
  let id = ids.get(question);
  if (id === undefined) {
    id = next++;
    ids.set(question, id);
  }
  return `question-${id}`;
}
