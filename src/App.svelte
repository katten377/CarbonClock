<script lang="ts">
  import { onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { invoke } from "@tauri-apps/api/core";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import {
    clock,
    history,
    cmd,
    lang,
    error,
    mini,
    duration,
    sum,
    type View,
    type Session,
  } from "./lib";
  import Icon from "./Icon.svelte";
  import { historyLoader } from "./history-loader";
  import { hotkeyLabel, miniHotkeyParts } from "./hotkey";
  import Timer from "./Timer.svelte";
  import Stats from "./Stats.svelte";
  import Settings from "./Settings.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import {
    askConfirmation,
    cancelConfirmation,
    confirmation,
  } from "./confirmation";
  let tab = $state(0);
  let historyFailed = $state(false);
  const loadHistory = historyLoader<Session>(
    () => invoke("dispatch", { op: "history", data: null }).catch(() => { historyFailed = true; return undefined; }),
    rows => { historyFailed = false; history.set(rows); }
  );
  let receivedClock = false;
  let period = $state("week");
  let filter = $state<string[] | null>(null);
  let section = $state("");
  function apply(v: View) {
    if (!v) return;
    const p = v.profile.prefs;
    const root = document.documentElement;
    root.dataset.theme =
      p.theme === "system" ? (v.dark ? "dark" : "light") : p.theme;
    root.dataset.accent = p.accent;
    root.lang = v.ru ? "ru" : "en";
    if (!$clock || v.ru !== $clock.ru)
      lang.set(v.ru ? (a, b) => a : (a, b) => b);
    v.profile.prefs.sync_breaks ??= true;
    if (v.notice === "restored" && $clock?.history !== v.history) {
      period = "week";
      filter = null;
    }
    clock.set(v);
    if (!mini) loadHistory(v.history);
  }
  onMount(() => {
    if (mini) document.documentElement.classList.add("mini");
    const listeners = [
      listen<View>("clock", (e) => { receivedClock = true; apply(e.payload); }),
      listen<string>("command-error", (e) => {
        if (!mini) error.set(e.payload);
      }),
      listen("schedule", () => {
        cancelConfirmation();
        section = "schedule";
        tab = 2;
        setTimeout(() => {
          document.getElementById("schedule")?.scrollIntoView();
          section = "";
        }, 50);
      }),
    ];
    let disposed = false, polling = false;
    let fallback: ReturnType<typeof setInterval> | undefined;
    async function poll() {
      if (disposed || polling) return;
      polling = true;
      const v = await cmd("get");
      if (!disposed && v) { apply(v as View); if ($error === "stopped") error.set(""); }
      polling = false;
    }
    Promise.allSettled(listeners).then(results => {
      if (disposed) return;
      if (results[0]?.status === "rejected") {
        error.set("stopped");
        fallback = setInterval(poll, 1000);
        void poll();
      } else {
        void cmd("get").then(v => {
          if (!disposed && !receivedClock && v) apply(v as View);
        });
      }
    });
    return () => {
      disposed = true;
      if (fallback) clearInterval(fallback);
      listeners.forEach(l => l.then(f => f()).catch(() => {}));
    };
  });
  let active = $derived(
    $clock?.profile.subjects.find(
      (s) =>
        s.id === ($clock?.current?.subject || $clock?.profile.prefs.selected) &&
        !s.archived,
    ) ?? $clock?.profile.subjects.find((s) => !s.archived),
  );
  let menu = $state(false);
  async function miniAction(op: string) {
    menu = false;
    const timed = ["start", "pause", "resume", "stop"].includes(op);
    if (
      (await cmd(op, timed ? { ver: $clock.ver, id: active?.id } : null)) !==
      undefined
    )
      error.set("");
  }
  $effect(() => {
    if (!$clock?.mini || $clock.through) menu = false;
  });
  let noticeCode = $derived(
    $clock?.failed ? "disk" : $clock?.notice === "cover" ? "cover" : $error || $clock?.notice || (historyFailed ? "historyLoad" : ""),
  );
  let isError = $derived(!["restored", "recovered"].includes(noticeCode));
  let message = $derived(
    (
      {
        invalid: $lang(
          "Проверьте данные или файл копии",
          "Check the values or backup file",
        ),
        busy: $lang(
          "Сначала завершите занятие или отдых",
          "End your session or break first",
        ),
        fileBusy: $lang("Операция с резервной копией уже выполняется", "A backup operation is already in progress"),
        cover: $lang("Не удалось показать окно отдыха", "Could not show the break window"),
        historyLoad: $lang("История пока недоступна. Повторяем чтение.", "History unavailable. Retrying."),
        mini: $lang("Не удалось изменить управление мини-окном", "Could not change mini-window controls"),
        hotkey: $lang(
          "Сочетание занято или недоступно. Выберите другое",
          "Shortcut unavailable. Choose another combination",
        ),
        startup: $lang(
          "Не удалось изменить автозапуск",
          "Could not change startup",
        ),
        recovered: $lang(
          "Время до последней записи сохранено в истории",
          "Recovered work up to the last save",
        ),
        restored: $lang("Копия восстановлена", "Backup restored"),
        disk: $lang("Не удалось записать данные", "Could not save data"),
        changed: $lang(
          "Данные изменились. Повторите действие",
          "Data changed. Try again",
        ),
        invalidValue: $lang(
          "Проверьте введённое значение",
          "Check the entered value",
        ),
        stopped: $lang(
          "Не удалось связаться с CarbonClock",
          "Could not connect to CarbonClock",
        ),
      } as Record<string, string>
    )[noticeCode] || $lang("Не удалось выполнить действие", "Action failed"),
  );
  function dismiss() {
    const shown = noticeCode;
    if ($clock?.notice === shown) cmd("ack", { notice: shown });
    if ($error === shown) error.set("");
  }
  function shortcut(e: KeyboardEvent) {
    if (e.ctrlKey && ["1", "2", "3"].includes(e.key)) {
      if ($confirmation || document.querySelector("dialog[open]")) {
        e.preventDefault();
        return;
      }
      tab = Number(e.key) - 1;
      e.preventDefault();
    }
  }
</script>

<svelte:window onkeydown={shortcut} />
{#if $clock}
  {#if mini}
    {const pass = $derived($clock.through)}
    {const toggle = $derived(
      !active
        ? "open"
        : $clock.running
          ? "pause"
          : $clock.current
            ? "resume"
            : "start",
    )}
    {const label = $derived(
      !active
        ? $lang("Добавить занятие", "Add activity")
        : $clock.running
          ? $lang("Пауза", "Pause")
          : $clock.current
            ? $lang("Продолжить", "Resume")
            : $lang("Начать", "Start"),
    )}
    <main class="floating" style:--opacity={$clock.profile.prefs.opacity + "%"}>
      {#if menu && !pass}
        {#each [["back", "back", $lang("Назад", "Back")], ["open", "expand", $lang("Открыть CarbonClock", "Open CarbonClock")], ["stop", "stop", $lang("Завершить", "Finish")], ["through", "pointer", $lang("Пропускать клики", "Click through") + " · " + hotkeyLabel($clock.profile.prefs.hotkey)], ["mini", "close", $lang("Скрыть", "Hide")]] as item}
          <button
            class="mini-key"
            title={item[2]}
            aria-label={item[2]}
            disabled={item[0] === "stop" && !$clock.current}
            onclick={() =>
              item[0] === "back" ? (menu = false) : miniAction(item[0])}
          >
            <Icon name={item[1]} />
          </button>
        {/each}
      {:else}
        <button
          class="drag"
          title={$error || $clock.failed
            ? message
            : active?.name || "CarbonClock"}
          onmousedown={(e) => {
            if (e.button === 0) getCurrentWindow().startDragging().catch(() => error.set("mini"));
          }}
        >
          {#if $error || $clock.failed}
            <span class="mini-status" role="alert" title={message}>
              <Icon name="warning" size={12} /><span>{message}</span>
            </span>
          {:else if $clock.profile.prefs.title && active && $clock.current}<span>
              {active.name}
            </span>{/if}
          <b class="digits">{duration(sum($clock.current))}</b>
        </button>
        {#if pass}<span class="pass-hint" title={hotkeyLabel($clock.profile.prefs.hotkey)}>
            <Icon name="pointer" size={15} /><small aria-label={hotkeyLabel($clock.profile.prefs.hotkey)}>
              {#each miniHotkeyParts($clock.profile.prefs.hotkey) as part, i}{#if i}+<wbr />{/if}{part}{/each}
            </small>
          </span>
        {:else}
          <button
            class="mini-key go"
            title={label}
            aria-label={label}
            onclick={() => miniAction(toggle)}
          >
            <Icon name={!active ? "plus" : $clock.running ? "pause" : "play"} />
          </button>
          <button
            class="mini-key"
            title={$lang("Меню", "Menu")}
            aria-label={$lang("Меню", "Menu")}
            onclick={() => (menu = true)}
          >
            <Icon name="more" />
          </button>
        {/if}
      {/if}
    </main>
  {:else}
    <header>
      <nav aria-label={$lang("Разделы", "Navigation")}>
        {#each [$lang("Таймер", "Timer"), $lang("Статистика", "Statistics"), $lang("Настройки", "Settings")] as name, i}
          <button
            class={{ chosen: tab === i }}
            aria-current={tab === i ? "page" : undefined}
            onclick={() => (tab = i)}
          >
            <Icon name={["clock", "stats", "settings"][i]} />{name}
          </button>
        {/each}
      </nav>
      <button
        class={["plain mini-toggle", { active: $clock.mini }]}
        title={$lang("Мини-режим", "Mini timer")}
        aria-pressed={$clock.mini}
        onclick={() => cmd("mini")}
      >
        <Icon name="mini" /><span>{$lang("Мини-режим", "Mini timer")}</span>
      </button>
    </header>
    {#if $clock.failed}
      <div class="banner notice-banner notice-error" role="alert">
        <div class="notice-content">
          <Icon name="warning" size={18} />
          <span>
            {$lang("Запись остановлена. Сохранено", "Saving stopped. Saved")}
            {duration($clock.saved)} (+{duration(
              Math.max(0, sum($clock.current) - $clock.saved),
            )})
          </span>
        </div>
        <div class="actions">
          <button onclick={() => cmd("retry")}>
            {$lang("Повторить", "Retry")}
          </button>
          <button
            onclick={async () => {
              if (
                await askConfirmation({
                  title: $lang("Выйти из CarbonClock?", "Exit CarbonClock?"),
                  message: $lang(
                    "Несохранённое время будет потеряно. Можно отменить выход и ещё раз попробовать сохранить данные.",
                    "Unsaved time will be lost. You can cancel and try saving again.",
                  ),
                  accept: $lang("Выйти", "Exit"),
                  cancel: $lang("Отмена", "Cancel"),
                })
              ) {
                if ($clock.failed) await cmd("force");
              }
            }}
          >
            {$lang("Выйти", "Exit")}
          </button>
        </div>
      </div>
    {:else if $error || $clock.notice || historyFailed}
      <div
        class={["banner", "notice-banner", { "notice-error": isError }]}
        role={isError ? "alert" : "status"}
      >
        <div class="notice-content">
          <Icon
            name={isError
              ? "warning"
              : noticeCode === "restored"
                ? "check"
                : "info"}
            size={18}
          /><span>{message}</span>
        </div>
        {#if $error || $clock.notice}
          <button
            class="plain icon"
            aria-label={$lang("Закрыть", "Close")}
            onclick={dismiss}
          >
            <Icon name="close" />
          </button>
        {/if}
      </div>
    {/if}
    {#if tab === 0}<Timer />{:else if tab === 1}<Stats
        bind:period
        bind:filter
      />{:else}<Settings {section} />{/if}
  {/if}
{:else if $error}
  <div class="banner notice-banner notice-error" role="alert">
    <div class="notice-content">
      <Icon name="warning" /><span>{message}</span>
    </div>
  </div>
{/if}
{#if !mini}<ConfirmDialog />{/if}
