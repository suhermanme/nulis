import { expect, test } from "vitest";
import { afterEdits, registerEditQueue, type EditQueue } from "./editQueues";

/** A queue like a view's: one thing after another. */
function queue(): EditQueue {
  let chain: Promise<unknown> = Promise.resolve();
  return (run) => {
    const result = chain.then(run, run);
    chain = result.catch(() => undefined);
    return result;
  };
}

test("a save runs after the edits before it and before those after it, in every view", async () => {
  const [first, second, other] = [queue(), queue(), queue()];
  const leave = [registerEditQueue("a", first), registerEditQueue("a", second), registerEditQueue("b", other)];
  const log: string[] = [];
  const edit = (name: string, ms: number) => async () => {
    await new Promise((resolve) => setTimeout(resolve, ms));
    log.push(name);
  };
  void first(edit("first", 20));
  void second(edit("second", 40));
  void other(edit("other document", 80));
  const saved = afterEdits("a", async () => { log.push("save"); return "saved"; });
  await Promise.all([first(edit("typed later", 0)), saved]);
  expect(await saved).toBe("saved");
  expect(log).toEqual(["first", "second", "save", "typed later"]);

  await expect(afterEdits("a", async () => { throw new Error("full disk"); })).rejects.toThrow("full disk");
  // A failed save does not block the next one, nor does a view that is gone.
  void first(() => new Promise(() => undefined));
  leave.forEach((remove) => remove());
  expect(await afterEdits("a", async () => "again")).toBe("again");
});
