<script module lang="ts">
  import { cmd } from "./lib";
  // Serialize capture leases across settings mount/unmount. A slow enable
  // cannot overtake the matching disable or a later editor.
  let captureQueue: Promise<unknown> = Promise.resolve();
  function captureRequest(enabled: boolean) {
    const next = captureQueue.then(() => cmd("hotkeyCapture", { enabled }));
    captureQueue = next.catch(() => undefined);
    return next;
  }
</script>

<script lang="ts">
  import { tick, onMount, onDestroy } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { lang, error } from "./lib";
  import { askConfirmation } from "./confirmation";
  import {
    DEFAULT_HOTKEY,
    effectiveHotkey,
    hotkeyLabel,
    chordFromEvent,
    needsGlobalWarning,
  } from "./hotkey";

  interface Props {
    value: string;
    disabled: boolean;
    commit: (chord: string) => Promise<unknown>;
  }
  let { value, disabled, commit }: Props = $props();
  let editing = $state(false);
  let ready = $state(false);
  let draft = $state("");
  let hint = $state("");
  let saving = $state(false);
  let trigger: HTMLButtonElement;
  let recorder = $state<HTMLButtonElement>();
  let timeout: ReturnType<typeof setTimeout>;
  let generation = 0;
  let alive = true;

  function stop(focus = true) {
    if (!editing) return;
    generation++;
    editing = false;
    ready = false;
    clearTimeout(timeout);
    void captureRequest(false);
    if (focus && alive) void tick().then(() => trigger?.focus());
  }
  async function begin() {
    if (disabled || editing) return;
    editing = true;
    draft = "";
    hint = "";
    const id = ++generation;
    const result = await captureRequest(true);
    if (id !== generation || !alive || !editing) return;
    if (result === undefined) {
      stop();
      return;
    }
    ready = true;
    timeout = setTimeout(() => stop(), 60000);
    await tick();
    recorder?.focus();
  }
  onMount(() => {
    const listener = listen<string>("hotkey-captured", (event) => {
      if (ready && editing && document.activeElement === recorder) {
        draft = effectiveHotkey(event.payload);
        hint = "";
      }
    });
    void listener.catch(() => { if (editing) stop(); });
    return () => {
      void listener.then((off) => off()).catch(() => {});
    };
  });
  onDestroy(() => {
    alive = false;
    stop(false);
  });

  function record(e: KeyboardEvent) {
    if (!ready || e.key === "Tab") return;
    e.preventDefault();
    e.stopPropagation();
    if (e.key === "Escape") {
      stop();
      return;
    }
    if (e.repeat || e.isComposing) return;
    const chord = chordFromEvent(e);
    if (chord) {
      draft = chord;
      hint = "";
    } else if (["Control", "Alt", "Shift"].includes(e.key) && !e.metaKey) {
      hint = $lang(
        "Теперь нажмите основную клавишу.",
        "Now press the main key.",
      );
    } else {
      hint = $lang(
        "Это сочетание недоступно. Выберите Ctrl / Alt / Shift и основную клавишу.",
        "This shortcut is unavailable. Choose Ctrl / Alt / Shift and a main key.",
      );
    }
  }
  async function save() {
    if (!draft || saving || !ready) return;
    saving = true;
    clearTimeout(timeout);
    const chosen = draft;
    try {
      if (
        needsGlobalWarning(chosen) &&
        !(await askConfirmation({
          title: $lang(
            "Назначить глобальное сочетание?",
            "Assign a global shortcut?",
          ),
          message:
            hotkeyLabel(chosen) +
            $lang(
              " может перехватывать привычную команду в других программах. Рекомендуем менее распространённое сочетание, например Ctrl + Shift + F9.",
              " may intercept a common shortcut in other apps. Choose a less common combination such as Ctrl + Shift + F9 when possible.",
            ),
          accept: $lang("Использовать", "Use shortcut"),
          cancel: $lang("Отмена", "Cancel"),
        }))
      )
        return;
      if (!alive || !editing) return;
      if ((await commit(chosen)) !== undefined) {
        if ($error === "hotkey") error.set("");
        stop();
      } else
        hint = $lang(
          "Сочетание не сохранено. Выберите другое или повторите.",
          "Shortcut not saved. Choose another or try again.",
        );
    } finally {
      saving = false;
      if (alive && editing) {
        void captureRequest(true);
        timeout = setTimeout(() => stop(), 60000);
      }
    }
  }
</script>

<svelte:window
  onblur={() => {
    if (!saving) stop(false);
  }}
  onkeydown={(e) => {
    if (editing && e.key === "Escape" && !saving) {
      e.preventDefault();
      e.stopPropagation();
      stop();
    }
  }}
/>
<div class="hotkey-picker">
  <div class="setting">
    <span>{$lang("Комбинация пропуска кликов", "Click-through shortcut")}</span>
    <button
      type="button"
      bind:this={trigger}
      class="hotkey-trigger"
      disabled={disabled || editing}
      aria-expanded={editing}
      onclick={begin}
      title={$lang("Изменить сочетание", "Change shortcut")}
    >
      {hotkeyLabel(value)}
    </button>
  </div>
  {#if editing}
    <div
      class="hotkey-editor"
      role="group"
      aria-label={$lang("Новое сочетание", "New shortcut")}
    >
      <button
        type="button"
        class="hotkey-recorder"
        bind:this={recorder}
        disabled={!ready || saving}
        aria-label={$lang("Записать сочетание клавиш", "Record shortcut")}
        onkeydown={record}
      >
        {draft
          ? hotkeyLabel(draft)
          : $lang("Нажмите сочетание", "Press shortcut")}
      </button>
      <small role="status">
        {hint ||
          $lang(
            "Сочетание работает во всех приложениях. Не выбирайте привычные команды. Esc — отмена. Windows / Command недоступна.",
            "This shortcut works across apps. Avoid common commands. Esc cancels. Windows / Command is unavailable.",
          )}
      </small>
      <div class="actions">
        <button
          type="button"
          class="plain"
          disabled={saving}
          onclick={() => {
            draft = DEFAULT_HOTKEY;
            hint = "";
          }}
        >
          {$lang("По умолчанию", "Default")}
        </button>
        <button type="button" disabled={saving} onclick={() => stop()}>
          {$lang("Отмена", "Cancel")}
        </button>
        <button
          type="button"
          class="primary"
          disabled={!draft || !ready || saving || disabled}
          onclick={save}
        >
          {$lang("Сохранить", "Save")}
        </button>
      </div>
    </div>
  {/if}
</div>
