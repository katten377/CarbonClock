<script lang="ts">
  import { preventDefault } from "svelte/legacy";

  import { tick } from "svelte";
  import { askConfirmation } from "./confirmation";
  import {
    clock,
    cmd,
    update,
    history,
    lang,
    sum,
    duration,
    error,
    countdown,
    localDay,
    until,
    type Subject,
  } from "./lib";
  import Icon from "./Icon.svelte";
  type GoalPart = number | undefined;
  let goals = $state<{ hours: GoalPart; minutes: GoalPart }[]>([]);
  function totalMinutes(index: number) {
    const parts = goals[index];
    return parts ? (parts.hours ?? 0) * 60 + (parts.minutes ?? 0) : 0;
  }
  let daily = $derived(totalMinutes(0)),
    weekly = $derived(totalMinutes(1));
  let editorError = $state("");
  let modal: HTMLDialogElement,
    draft: Subject = $state(blank()),
    candidate = $state(""),
    archive = $state(false),
    name = $state(""),
    drag = $state("");
  function weekStart(d: string) {
    let a = new Date(d + "T12:00");
    a.setDate(a.getDate() - ((a.getDay() + 6) % 7));
    return localDay(a);
  }
  function aggregate(sessions: typeof $history, d: string, first: string) {
    let acc: Record<string, { day: number; week: number }> = {};
    for (const s of sessions) {
      const row = (acc[s.subject] ??= { day: 0, week: 0 });
      for (const x of s.segments) {
        if (x.date === d) row.day += x.ms;
        if (x.date >= first && x.date <= d) row.week += x.ms;
      }
    }
    return acc;
  }
  function blank(n = ""): Subject {
    return {
      name: n.trim(),
      id: crypto.randomUUID(),
      color: "",
      daily: 0,
      weekly: 0,
      archived: false,
    };
  }
  async function edit(s = blank()) {
    editorError = "";
    draft = { ...s };
    goals = [s.daily, s.weekly].map((n) => ({
      hours: Math.floor(n / 60),
      minutes: n % 60,
    }));
    await tick();
    modal.showModal();
    modal.querySelector("input")?.focus();
  }
  async function save(s: Subject) {
    if (!s.name.trim()) return;
    const next = list.filter((x) => x.id !== s.id && !x.archived)[0];
    const exists = list.some((x) => x.id === s.id);
    const selected =
      s.archived && active?.id === s.id
        ? next?.id || ""
        : !exists && !v.current
          ? s.id
          : p.selected;
    const result = await update(
      v,
      { selected },
      exists ? list.map((x) => (x.id === s.id ? s : x)) : [...list, s],
    );
    if (result !== undefined) {
      modal?.close();
      name = "";
      if (!s.archived) archive = false;
    } else {
      editorError = $lang(
        "Не удалось сохранить занятие. Проверьте данные и повторите.",
        "Could not save the activity. Check the values and try again.",
      );
    }
  }
  async function removeHistory() {
    const id = draft.id;
    const subject = list.find((s) => s.id === id && s.archived);
    if (!subject) return;
    const historyRevision = v.history;
    if (
      !(await askConfirmation({
        title: $lang("Удалить историю занятия?", "Delete activity history?"),
        message:
          $lang("Все записи времени занятия «", "All time records for “") +
          subject.name +
          $lang(
            "» будут удалены без возможности отмены. Само занятие останется в архиве.",
            "” will be permanently deleted. The activity will stay in the archive.",
          ),
        accept: $lang("Удалить историю", "Delete history"),
        cancel: $lang("Отмена", "Cancel"),
      }))
    )
      return;
    if (
      v.history !== historyRevision ||
      !list.some((s) => s.id === id && s.archived)
    ) {
      error.set("changed");
      editorError = $lang(
        "Данные изменились. Повторите действие.",
        "Data changed. Try again.",
      );
      return;
    }
    if ((await cmd("delete", { id, ver: v.ver, history: historyRevision })) !== undefined) modal?.close();
    else
      editorError = $lang(
        "Не удалось удалить историю. Повторите действие.",
        "Could not delete history. Try again.",
      );
  }
  function select(s: Subject) {
    if (v.current) {
      candidate = s.id === active?.id ? "" : s.id;
      return;
    }
    update(v, { selected: s.id });
  }
  function move(id: string, to: number) {
    const from = list.findIndex((x) => x.id === id);
    if (from < 0 || to < 0 || to >= list.length) return;
    const ordered = [...list];
    ordered.splice(to, 0, ...ordered.splice(from, 1));
    update(v, {}, ordered);
  }
  function action(op: string, id?: string) {
    cmd(op, { id, ver: v.ver });
    candidate = "";
  }
  function goal(n: number) {
    return (
      (n >= 60 ? Math.floor(n / 60) + $lang(" ч", " h") : "") +
      (n % 60 ? " " + (n % 60) + $lang(" мин", " min") : "")
    );
  }
  let v = $derived($clock);
  let p = $derived(v.profile.prefs);
  let list = $derived(v.profile.subjects);
  let active = $derived(
    list.find(
      (s) => s.id === (v.current?.subject || p.selected) && !s.archived,
    ) || list.find((s) => !s.archived),
  );
  let today = $derived(localDay(v ? new Date() : undefined));
  let monday = $derived(weekStart(today));
  let completedTotals = $derived(aggregate($history, today, monday));
  let totals = $derived.by(() => {
    const current = v.current;
    if (!current) return completedTotals;
    const active = aggregate([current], today, monday)[current.subject];
    const before = completedTotals[current.subject] || { day: 0, week: 0 };
    return {
      ...completedTotals,
      [current.subject]: { day: before.day + active.day, week: before.week + active.week },
    };
  });
  let total = $derived(Object.values(totals).reduce((n, x) => n + x.day, 0));
  let now = $derived(v && new Date());
  let limit = $derived(v.blocked ? until(p) : "");
</script>

<svelte:window
  onkeydown={(e) => {
    if (e.key === "Escape") candidate = "";
  }}
/>
{#snippet dial()}
  <svg class="dial" viewBox="-80 -80 160 160" aria-hidden="true">
    <circle r="77" stroke="var(--line)" fill="var(--field)" />
    <circle r="73" stroke="var(--line)" fill="var(--deep)" />
    {#each Array(60) as _, i}
      <path
        transform={"rotate(" + i * 6 + ")"}
        d={i % 5 ? "M0 -68v4" : "M0 -68v10"}
        stroke={i % 5
          ? "var(--edge)"
          : i % 15
            ? "var(--quiet)"
            : "var(--accent)"}
        stroke-width={i % 5 ? 1 : 2.5}
      />
    {/each}
    <g
      fill="var(--quiet)"
      font-size="10"
      letter-spacing="2"
      text-anchor="middle"
    >
      <text y="-34">XII</text><text y="42">VI</text>
    </g>
    <g stroke-linecap="round" stroke="var(--text)">
      <path
        transform={"rotate(" +
          (now.getHours() * 30 + now.getMinutes() / 2) +
          ")"}
        d="M0 4V-34"
        stroke-width="5"
      />
      <path
        transform={"rotate(" +
          (now.getMinutes() * 6 + now.getSeconds() / 10) +
          ")"}
        d="M0 5V-52"
        stroke-width="3"
      />
      <path
        transform={"rotate(" + now.getSeconds() * 6 + ")"}
        stroke="var(--accent)"
        d="M0 13V-62"
        stroke-width="1.5"
      />
    </g>
    <circle r="4" fill="var(--accent)" /><circle r="1.5" fill="var(--deep)" />
  </svg>
{/snippet}
{#snippet breakStatus()}
  {#if v.failed}
    {$lang("Ошибка сохранения", "Saving stopped")}
  {:else if v.rest}
    {$lang("Отдых", "Break")} · {countdown(v.remaining)}
  {:else if p.muted}
    {$lang("Перерывы выключены", "Breaks disabled")}
  {:else if v.blocked && (p.eyes || p.pomo)}
    {$lang("Без перерывов по расписанию", "Scheduled exception")}
    {limit ? $lang("до ", "until ") + limit : ""}
  {:else if v.screenPaused && (p.eyes || p.pomo)}
    {$lang("Экран отключён или заблокирован", "Screen unavailable")}
  {:else if v.next != null}
    <Icon name={v.eyeNext ? "eye" : "clock"} size={16} />
    {v.retrying ? $lang("Повтор перерыва через", "Retry break in") :
      v.eyeNext ? $lang("До отдыха для глаз", "Eye break in") :
      v.longNext ? $lang("До длинного отдыха", "Long break in") :
      $lang("До перерыва", "Next break in")}
    <span class="digits">{countdown(v.next)}</span>
  {:else if v.current && !v.running}
    {$lang("На паузе", "Paused")}
  {:else if v.running}
    {$lang("Идёт занятие", "In progress")}
  {:else}
    <Icon name="eye" size={16} />{p.eyes ? $lang("Защита глаз включена", "Eye protection on") : $lang("Защита глаз выключена", "Eye protection off")}
  {/if}
{/snippet}
<main class="timer">
  {#if !active && !archive}
    <div class="welcome">
      <form class="first" onsubmit={preventDefault(() => save(blank(name)))}>
        {@render dial()}
        <h1>{$lang("Чем займёмся сегодня?", "What will you work on?")}</h1>
        <div class="inline">
          <input
            aria-label={$lang("Название занятия", "Activity name")}
            required
            maxlength="120"
            placeholder={$lang("Название занятия", "Activity name")}
            bind:value={name}
          /><button class="primary" disabled={!name.trim()}>
            <Icon name="plus" />{$lang("Добавить", "Add")}
          </button>
        </div>
        <div class="samples">
          {#each [$lang("Программирование", "Programming"), $lang("Английский", "English"), $lang("Математика", "Math")] as sample}<button
              type="button"
              onclick={() => (name = sample)}
            >
              {sample}
            </button>{/each}
        </div>
      </form>
    </div>
    <footer class="welcome-foot">
      <span>{@render breakStatus()}</span>
      {#if list.length}<button class="plain" onclick={() => (archive = true)}>
          {$lang("Архив", "Archive")}
        </button>{:else}<small>
          {$lang(
            "При закрытии окно свернётся в трей",
            "Closing the window keeps the app in the tray",
          )}
        </small>{/if}
    </footer>
  {:else}
    {#if active}
      <section class="counter">
        {@render dial()}
        <div class="reading">
          <div class="subject-name">{active.name}</div>
          <div class="time digits">
            <span>{duration(sum(v.current)).split(":")[0]}</span>{duration(
              sum(v.current),
            ).slice(-6)}
          </div>
          <div class="hint">
            {@render breakStatus()}
          </div>
        </div>
        <div class="actions">
          {#if v.rest}{#if !v.hidden}<button onclick={() => cmd("end")}>
                {$lang("Закончить отдых", "End break")}
              </button>{/if}
          {:else}
            <button
              class="primary"
              disabled={v.failed}
              onclick={() =>
                action(
                  v.running ? "pause" : v.current ? "resume" : "start",
                  active?.id,
                )}
            >
              <Icon name={v.running ? "pause" : "play"} />{v.running
                ? $lang("Пауза", "Pause")
                : v.current
                  ? $lang("Продолжить", "Resume")
                  : $lang("Начать", "Start")}
            </button>
            {#if v.current}<button onclick={() => action("stop")}>
                <Icon name="stop" />{$lang("Завершить", "Finish")}
              </button>{/if}
          {/if}
        </div>
      </section>
    {/if}
    <div class="heading">
      <h2>{archive ? $lang("Архив", "Archive") : $lang("Сегодня", "Today")}</h2>
      {#if !archive}<b class="digits">{duration(total)}</b>{/if}
    </div>
    <div class="subjects">
      {#each list as s, i (s.id)}
        {#if s.archived === archive}
          {const amount = $derived(totals[s.id] || { day: 0, week: 0 })}
          {const target = $derived(s.daily || s.weekly)}
          <div
            class={["subject", { selected: s.id === active?.id }]}
            role="group"
            draggable="true"
            ondragstart={() => (drag = s.id)}
            ondragover={preventDefault(() => {})}
            ondrop={() => move(drag, i)}
            oncontextmenu={preventDefault(() => edit(s))}
          >
            <button
              class="subject-select"
              aria-pressed={s.id === active?.id}
              onkeydown={(e) => {
                if (e.shiftKey && e.key === "F10") {
                  e.preventDefault();
                  edit(s);
                }
              }}
              onclick={() => (archive ? edit(s) : select(s))}
            >
              <span class="row-name">
                {#if s.color}<i style:background={s.color}></i>{/if}<span>
                  {s.name}
                </span>{#if s.id === active?.id}<Icon
                    name="check"
                    size={16}
                  />{/if}
              </span>
              <span class="goal">
                {#if target}<progress
                    aria-label={s.daily
                      ? $lang("Цель на день", "Daily goal")
                      : $lang("Цель на неделю", "Weekly goal")}
                    max={target * 60000}
                    value={s.daily ? amount.day : amount.week}
                  ></progress><small>
                    {goal(target)}{s.daily
                      ? $lang("/день", "/day")
                      : $lang("/нед", "/wk")}
                  </small>{/if}
              </span>
              <span class="digits">{duration(amount.day)}</span>
            </button>
            <button
              class="icon plain row-edit"
              aria-label={$lang("Изменить ", "Edit ") + s.name}
              onclick={() => edit(s)}
            >
              <Icon name="more" />
            </button>
          </div>
          {#if v.current && candidate === s.id && active?.id !== s.id}
            <div class="actions switch">
              <button class="primary" onclick={() => action("switch", s.id)}>
                {v.running
                  ? $lang("Переключиться", "Switch activity")
                  : $lang("Завершить и начать", "Finish and start")}
              </button><button onclick={() => (candidate = "")}>
                {$lang("Отмена", "Cancel")}
              </button>
            </div>
          {/if}
        {/if}
      {/each}
      {#if archive && !list.some((s) => s.archived)}<p>
          {$lang("Архив пуст", "Archive is empty")}
        </p>{/if}
    </div>
    <footer>
      {#if active && !archive}<button class="plain" onclick={() => edit()}>
          <Icon name="plus" />{$lang("Добавить занятие", "Add activity")}
        </button>{/if}
      {#if archive || list.some((s) => s.archived)}<button
          class="plain"
          onclick={() => (archive = !archive)}
        >
          <Icon name={archive ? "back" : "archive"} />{archive
            ? $lang("Назад", "Back")
            : $lang("Архив", "Archive")}
        </button>{/if}
    </footer>
  {/if}
</main>
<dialog bind:this={modal} aria-labelledby="activity-dialog-title">
  {#if draft}
    {const ix = $derived(list.findIndex((x) => x.id === draft.id))}
    <form
      oninput={() => (editorError = "")}
      oninvalidcapture={(e) => {
        e.preventDefault();
        if (!editorError) (e.target as HTMLElement)?.focus();
        editorError = $lang(
          "Проверьте название и значения целей.",
          "Check the name and goal values.",
        );
      }}
      onsubmit={preventDefault(() =>
        save({ ...draft, daily, weekly, name: draft.name.trim() }),
      )}
    >
      <h2 id="activity-dialog-title">
        {ix === -1
          ? $lang("Новое занятие", "New activity")
          : $lang("Занятие", "Activity")}
      </h2>
      <label>
        {$lang("Название", "Name")}<input
          required
          maxlength="120"
          bind:value={draft.name}
        />
      </label>
      <div class="inline">
        <label>
          {$lang("Цвет", "Color")}<input
            type="color"
            value={draft.color || "#9ad5cc"}
            oninput={(e) => (draft.color = e.currentTarget.value)}
          />
        </label>
        <button
          type="button"
          class="plain"
          onclick={() => (draft.color = "")}
          disabled={!draft.color}
        >
          {$lang("Убрать цвет", "Clear color")}
        </button>
      </div>
      {#each goals as parts, k}
        <div class="inline">
          <span>
            {k
              ? $lang("Цель на неделю", "Weekly goal")
              : $lang("Цель на день", "Daily goal")}
          </span>
          <label>
            <input
              type="number"
              aria-label={k
                ? $lang("Часы в неделю", "Hours per week")
                : $lang("Часы в день", "Hours per day")}
              min="0"
              max={k ? 168 : 24}
              required
              bind:value={parts.hours}
              aria-describedby="goal-hint"
            />{$lang("ч", "h")}
          </label>
          <label>
            <input
              type="number"
              aria-label={k
                ? $lang("Минуты в неделю", "Minutes per week")
                : $lang("Минуты в день", "Minutes per day")}
              min="0"
              max={parts.hours === (k ? 168 : 24) ? 0 : 59}
              required
              bind:value={parts.minutes}
              aria-describedby="goal-hint"
            />{$lang("мин", "min")}
          </label>
        </div>
      {/each}
      <small id="goal-hint" aria-live="polite">
        {#if daily && weekly}
          {$lang(
            "На таймере видна дневная цель, в статистике за неделю — недельная.",
            "The timer shows your daily goal. Weekly statistics show your weekly goal.",
          )}
        {:else if daily}
          {$lang(
            "Дневная цель видна на таймере и в статистике за день.",
            "Your daily goal appears on the timer and in daily statistics.",
          )}
        {:else if weekly}
          {$lang(
            "Недельная цель видна на таймере и в статистике за неделю.",
            "Your weekly goal appears on the timer and in weekly statistics.",
          )}
        {:else}
          {$lang(
            "Оставьте нули, если цель не нужна.",
            "Set both values to zero to disable a goal.",
          )}
        {/if}
      </small>
      {#if ix >= 0}
        <div class="inline">
          <button
            type="button"
            class="icon"
            aria-label={$lang("Выше", "Move up")}
            disabled={ix === 0}
            onclick={() => move(draft.id, ix - 1)}
          >
            <Icon name="up" />
          </button>
          <button
            type="button"
            class="icon"
            aria-label={$lang("Ниже", "Move down")}
            disabled={ix === list.length - 1}
            onclick={() => move(draft.id, ix + 1)}
          >
            <Icon name="down" />
          </button>
          <button
            type="button"
            disabled={v.current?.subject === draft.id || !draft.name.trim()}
            onclick={() => {
              if (modal.querySelector("form")?.reportValidity())
                save({ ...draft, daily, weekly, name: draft.name.trim(), archived: !draft.archived });
            }}
          >
            {draft.archived
              ? $lang("Вернуть", "Unarchive")
              : $lang("В архив", "Archive")}
          </button>
          {#if draft.archived}<button
              type="button"
              class="danger"
              onclick={removeHistory}
            >
              {$lang("Удалить историю", "Delete history")}
            </button>{/if}
        </div>
      {/if}
      {#if editorError}
        <div class="notice-inline notice-error" role="alert">
          <Icon name="warning" size={16} /><span>{editorError}</span>
        </div>
      {/if}
      <div class="actions">
        <button type="button" onclick={() => modal.close()}>
          {$lang("Отмена", "Cancel")}
        </button><button class="primary" disabled={!draft.name.trim()}>
          {$lang("Сохранить", "Save")}
        </button>
      </div>
    </form>
  {/if}
</dialog>
