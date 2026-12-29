import test from "node:test";
import assert from "node:assert/strict";
import {
  chordFromEvent,
  effectiveHotkey,
  hotkeyLabel,
  miniHotkeyParts,
  DEFAULT_HOTKEY,
  needsGlobalWarning,
} from "../src/hotkey.ts";
const key = (code, modifiers = {}) => ({
  code,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  metaKey: false,
  ...modifiers,
});
test("legacy display stays equivalent without mutating persisted value", () => {
  assert.equal(effectiveHotkey("M"), DEFAULT_HOTKEY);
  assert.equal(hotkeyLabel("J"), "Ctrl + Alt + J");
  assert.deepEqual(miniHotkeyParts("Ctrl+Alt+Shift+PageDown"), [
    "Ctrl",
    "Alt",
    "Shift",
    "PgDn",
  ]);
});
test("capture all sensible modifier combinations and physical keys", () => {
  assert.equal(chordFromEvent(key("KeyM", { ctrlKey: true })), "Ctrl+M");
  assert.equal(
    chordFromEvent(key("Digit7", { altKey: true, shiftKey: true })),
    "Alt+Shift+7",
  );
  assert.equal(chordFromEvent(key("F9", { shiftKey: true })), "Shift+F9");
  assert.equal(
    chordFromEvent(
      key("ArrowUp", { ctrlKey: true, shiftKey: true, altKey: true }),
    ),
    "Ctrl+Alt+Shift+Up",
  );
  assert.equal(
    chordFromEvent(key("PageDown", { ctrlKey: true })),
    "Ctrl+PageDown",
  );
});
test("reject bare typing, reserved/unsafe combinations, meta and AltGraph", () => {
  for (const e of [
    key("KeyA"),
    key("KeyA", { shiftKey: true }),
    key("KeyF", { shiftKey: true }),
    key("F12", { ctrlKey: true }),
    key("Space", { altKey: true }),
    key("F4", { altKey: true, ctrlKey: true }),
    key("Delete", { altKey: true, ctrlKey: true }),
    key("Tab", { altKey: true }),
    key("Escape", { ctrlKey: true }),
    key("KeyM", { ctrlKey: true, metaKey: true }),
    key("KeyM", { ctrlKey: true, altKey: true, getModifierState: () => true }),
  ])
    assert.equal(chordFromEvent(e), null, JSON.stringify(e));
});

test("single modifier printable chords need explicit global warning", () => {
  for (const chord of ["Ctrl+C", "Alt+7", "Ctrl+J", "Ctrl+PageDown", "Ctrl+Backspace", "Alt+Left", "Ctrl+Shift+T"])
    assert.equal(needsGlobalWarning(chord), true);
  for (const chord of [
    "Ctrl+Shift+F9",
    "Ctrl+Alt+M",
    "Shift+F2",
  ])
    assert.equal(needsGlobalWarning(chord), false);
});
