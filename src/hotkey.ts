export const DEFAULT_HOTKEY = "Ctrl+Alt+M";

export function effectiveHotkey(value: string) {
  return /^[A-Z]$/.test(value) ? "Ctrl+Alt+" + value : value;
}

export function needsGlobalWarning(value: string) {
  return /^(Ctrl|Alt)\+(?!F(?:[1-9]|10|11)$)[^+]+$/.test(value) || /^(Ctrl\+Shift|Alt\+Shift)\+[A-Z0-9]$/.test(value);
}

export function hotkeyLabel(value: string) {
  return effectiveHotkey(value).split("+").join(" + ");
}

export function miniHotkeyParts(value: string) {
  return effectiveHotkey(value)
    .split("+")
    .map(
      (part) =>
        (
          ({
            PageUp: "PgUp",
            PageDown: "PgDn",
            Backspace: "Bksp",
            Insert: "Ins",
            Delete: "Del",
          }) as Record<string, string>
        )[part] ?? part,
    );
}

type KeyInput = Pick<
  KeyboardEvent,
  "code" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey"
> & {
  getModifierState?: (key: string) => boolean;
};

const special: Record<string, string> = {
  Backspace: "Backspace",
  Enter: "Enter",
  Space: "Space",
  PageUp: "PageUp",
  PageDown: "PageDown",
  End: "End",
  Home: "Home",
  ArrowLeft: "Left",
  ArrowUp: "Up",
  ArrowRight: "Right",
  ArrowDown: "Down",
  Insert: "Insert",
  Delete: "Delete",
};

export function chordFromEvent(e: KeyInput): string | null {
  if (e.metaKey || e.getModifierState?.("AltGraph")) return null;
  const key = /^Key[A-Z]$/.test(e.code)
    ? e.code.slice(3)
    : /^Digit[0-9]$/.test(e.code)
      ? e.code.slice(5)
      : /^F(?:[1-9]|10|11)$/.test(e.code)
        ? e.code
        : special[e.code];
  if (!key || !(e.ctrlKey || e.altKey || e.shiftKey)) return null;
  if (
    (!e.ctrlKey && !e.altKey && !/^F[0-9]+$/.test(key)) ||
    (e.altKey && ["F4", "Space"].includes(key)) ||
    (e.ctrlKey && e.altKey && key === "Delete")
  )
    return null;
  return [
    e.ctrlKey ? "Ctrl" : "",
    e.altKey ? "Alt" : "",
    e.shiftKey ? "Shift" : "",
    key,
  ]
    .filter(Boolean)
    .join("+");
}
