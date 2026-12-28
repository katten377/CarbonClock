<script lang="ts">
  import { onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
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
  import Timer from "./Timer.svelte";
  import Stats from "./Stats.svelte";
  import Settings from "./Settings.svelte";
  let tab = $state(0),
    loaded = -1;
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
    if (!mini && loaded !== v.history) {
      loaded = v.history;
      cmd("history").then((xs) => {
        if (loaded === v.history && Array.isArray(xs))
          history.set(xs as Session[]);
      });
    }
  }
  onMount(() => {
    if (mini) document.documentElement.classList.add("mini");
    const listeners = [
      listen<View>("clock", (e) => apply(e.payload)),
      listen("schedule", () => {
        section = "schedule";
        tab = 2;
        setTimeout(() => {
          document.getElementById("schedule")?.scrollIntoView();
          section = "";
        }, 50);
      }),
    ];
    Promise.all(listeners)
      .then(() => cmd("get"))
      .then((v) => apply(v as View));
    return () => listeners.forEach((l) => l.then((f) => f()));
  });
  let active = $derived(
    $clock?.profile.subjects.find(
      (s) =>
        s.id === ($clock?.current?.subject || $clock?.profile.prefs.selected),
    ) ?? $clock?.profile.subjects.find((s) => !s.archived),
  );
  let menu = $state(false);
  function miniAction(op: string) {
    menu = false;
    cmd(op, { ver: $clock.ver, id: active?.id });
  }
  $effect(() => {
    if (!$clock?.mini || $clock.through) menu = false;
  });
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
        hotkey: $lang(
          "Сочетание занято. Выберите другую клавишу",
          "Shortcut unavailable. Choose another key",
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
      } as Record<string, string>
    )[$error || $clock?.notice] ||
      $lang("Не удалось выполнить действие", "Action failed"),
  );
  function dismiss() {
    error.set("");
    cmd("ack");
  }
  function shortcut(e: KeyboardEvent) {
    if (e.ctrlKey && ["1", "2", "3"].includes(e.key)) {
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
        {#each [["back", "back", $lang("Назад", "Back")], ["open", "expand", $lang("Открыть CarbonClock", "Open CarbonClock")], ["stop", "stop", $lang("Завершить", "Finish")], ["through", "pointer", $lang("Пропускать клики", "Click through") + " · Ctrl+Alt+" + $clock.profile.prefs.hotkey], ["mini", "close", $lang("Скрыть", "Hide")]] as item}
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
          title={active?.name || "CarbonClock"}
          onmousedown={(e) => {
            if (e.button === 0) getCurrentWindow().startDragging();
          }}
        >
          {#if $clock.profile.prefs.title && active && $clock.current}<span>
              {active.name}
            </span>{/if}
          <b class="digits">{duration(sum($clock.current))}</b>
        </button>
        {#if pass}<span class="pass-hint">
            <Icon name="pointer" size={15} /><small>
              Ctrl Alt {$clock.profile.prefs.hotkey}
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
      <div class="banner" role="alert">
        {$lang("Запись остановлена. Сохранено", "Saving stopped. Saved")}
        {duration($clock.saved)} (+{duration(
          Math.max(0, sum($clock.current) - $clock.saved),
        )})<button onclick={() => cmd("retry")}>
          {$lang("Повторить", "Retry")}
        </button><button
          onclick={() => {
            if (
              confirm(
                $lang(
                  "Выйти с потерей несохранённого времени?",
                  "Exit and lose unsaved time?",
                ),
              )
            )
              cmd("force");
          }}
        >
          {$lang("Выйти", "Exit")}
        </button>
      </div>
    {:else if $error || $clock.notice}
      <div class="banner" role="status">
        {message}<button
          class="plain icon"
          aria-label={$lang("Закрыть", "Close")}
          onclick={dismiss}
        >
          <Icon name="close" />
        </button>
      </div>
    {/if}
    {#if tab === 0}<Timer />{:else if tab === 1}<Stats
        bind:period
        bind:filter
      />{:else}<Settings {section} />{/if}
  {/if}
{:else if $error}<p role="alert">{message}</p>{/if}
