import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import {
  askConfirmation,
  cancelConfirmation,
  confirmation,
  settleConfirmation,
} from "../src/confirmation.ts";

const request = {
  title: "Delete?",
  message: "Only the selected item",
  accept: "Delete",
  cancel: "Cancel",
};

test("a confirmation resolves only on its explicit matching decision", async () => {
  let current;
  const unsubscribe = confirmation.subscribe((value) => (current = value));
  const result = askConfirmation(request);
  assert.deepEqual({ ...current, id: 0 }, { ...request, id: 0 });
  const id = current.id;
  settleConfirmation(id + 1, true);
  assert.equal(current.id, id);
  settleConfirmation(id, true);
  assert.equal(await result, true);
  assert.equal(current, null);
  unsubscribe();
});

test("cancel and overlapping destructive requests fail closed", async () => {
  let current;
  const unsubscribe = confirmation.subscribe((value) => (current = value));
  const first = askConfirmation(request);
  const oldId = current.id;
  assert.equal(
    await askConfirmation({ ...request, title: "Another delete" }),
    false,
  );
  assert.equal(current.id, oldId);
  cancelConfirmation();
  assert.equal(await first, false);
  const next = askConfirmation(request);
  const newId = current.id;
  assert.notEqual(newId, oldId);
  settleConfirmation(oldId, true);
  assert.equal(current.id, newId);
  settleConfirmation(newId, false);
  assert.equal(await next, false);
  assert.equal(current, null);
  unsubscribe();
});

test("webview source does not call native JS alert, confirm or prompt", () => {
  const sources = readdirSync(new URL("../src/", import.meta.url)).filter(
    (file) => /\.(?:svelte|ts|js)$/.test(file),
  );
  assert.ok(sources.length >= 10);
  for (const file of sources) {
    const source = readFileSync(
      new URL("../src/" + file, import.meta.url),
      "utf8",
    );
    assert.doesNotMatch(source, /\b(?:alert|confirm|prompt)\s*\(/, file);
  }
});
