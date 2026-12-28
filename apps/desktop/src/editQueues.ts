/**
 * The queues in which each view applies edits, by document. A save asked for
 * right after typing joins them, so it runs after those edits and before any
 * typed later.
 */
export type EditQueue = <T>(run: () => Promise<T>) => Promise<T>;

const queues = new Map<string, Set<EditQueue>>();

/** Adds a view's queue; the returned function takes it away again. */
export function registerEditQueue(documentId: string, queue: EditQueue): () => void {
  const open = queues.get(documentId) ?? new Set<EditQueue>();
  open.add(queue);
  queues.set(documentId, open);
  return () => {
    open.delete(queue);
    if (open.size === 0 && queues.get(documentId) === open) queues.delete(documentId);
  };
}

/** Runs once every edit already asked for in any view of the document is done. */
export function afterEdits<T>(documentId: string, run: () => Promise<T>): Promise<T> {
  return [...queues.get(documentId) ?? []]
    .reduceRight<() => Promise<T>>((next, queue) => () => queue(next), run)();
}
