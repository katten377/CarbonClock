<script lang="ts">
  import { onMount, tick } from "svelte";
  import { clock, lang, history, duration, localDay, error } from "./lib";
  import {
    aggregate,
    combineAggregates,
    intensity,
    quartiles,
    shift,
    bounds,
    date,
    monday,
    minDay,
    validDay,
  } from "./stats.js";
  import Icon from "./Icon.svelte";
  let initial = localDay(),
    day = $state(initial),
    from = $state(shift(initial, -6)),
    to = $state(initial);
  let today = $derived(localDay($clock ? new Date() : undefined));
  let {
    period = $bindable(),
    filter = $bindable(),
  }: { period: string; filter: string[] | null } = $props();
  let detail = $state(""),
    hint = $state(""),
    picker: HTMLDetailsElement;
  function calendar(a: string, b: string) {
    const out: string[] = [];
    for (let d = a; d <= b && out.length < 3700;) {
      out.push(d);
      const next = shift(d, 1);
      if (next <= d) break;
      d = next;
    }
    return out;
  }
  function toggle(id: string, on: boolean) {
    const choice = new Set(filter ?? all.map((x) => x.id));
    if (on) choice.add(id);
    else choice.delete(id);
    filter = [...choice];
  }
  function dateValue(input: HTMLInputElement, previous: string) {
    if (input.validity.valid && validDay(input.value)) {
      if ($error === "invalidValue") error.set("");
      return input.value;
    }
    input.value = previous;
    error.set("invalidValue");
    return null;
  }
  function move(n: number) {
    day = n === 0 ? today : n === -1 ? shift(start, -1) : shift(end, 1);
    detail = "";
    focusDay(day, false);
  }
  async function focusDay(d: string, focus = true) {
    await tick();
    const cell = document.getElementById("d" + d);
    if (focus) cell?.focus();
    else cell?.scrollIntoView({ block: "nearest", inline: "center" });
  }
  function key(e: KeyboardEvent, d: string) {
    const n = (
      { ArrowLeft: -7, ArrowRight: 7, ArrowDown: 1, ArrowUp: -1 } as Record<
        string,
        number
      >
    )[e.key];
    if (n) {
      e.preventDefault();
      focusDay(shift(d, n));
    }
    if (e.key === "Escape") {
      detail = "";
      hint = "";
    }
  }
  onMount(() => {
    focusDay(day, false);
  });
  let all = $derived($clock.profile.subjects);
  let current = $derived($clock.current);
  let hasSessions = $derived(!!current || $history.length > 0);
  let [start, end] = $derived(bounds(day, period, from, to));
  let completed = $derived(aggregate($history, filter, start, end, detail));
  let completedBaseline = $derived(aggregate($history, null, start, end, ""));
  let data = $derived(current
    ? combineAggregates(aggregate([current], filter, start, end, detail), completed)
    : completed);
  let baseline = $derived(current
    ? combineAggregates(aggregate([current], null, start, end, ""), completedBaseline)
    : completedBaseline);
  let locale = $derived($clock.ru ? "ru-RU" : "en-GB");
  let pretty = $derived(
    new Intl.DateTimeFormat(locale, {
      day: "numeric",
      month: "short",
      year: "numeric",
      timeZone: "UTC",
    }),
  );
  let fullFirst = $derived(monday(start.slice(0, 4) + "-01-01"));
  let last = $derived(
    period === "week" && end.slice(0, 4) !== start.slice(0, 4)
      ? end
      : end.slice(0, 4) + "-12-31",
  );
  let first = $derived(fullFirst < shift(last, -3692) ? monday(shift(last, -3692)) : fullFirst);
  let selected = $derived(detail || (period === "range" ? (start < first ? first : start) : day));
  let caption = $derived(
    (
      {
        day: $lang("за день", "this day"),
        week: $lang("за неделю", "this week"),
        month: $lang("за месяц", "this month"),
        year: $lang("за год", "this year"),
        range: $lang("за период", "in range"),
      } as Record<string, string>
    )[period],
  );
  let cells = $derived(calendar(first, last));

  let cuts = $derived.by(() => {
    return quartiles(cells.map((d) => baseline.days.get(d) || 0));
  });
  let units = $derived(
    $lang(
      ["День", "Неделя", "Месяц", "Год", "Диапазон"].join("|"),
      ["Day", "Week", "Month", "Year", "Range"].join("|"),
    ).split("|"),
  );
</script>

<main class="stats scroll">
  <div class="tools">
    <details bind:this={picker} class="filter">
      <summary>
        {filter === null
          ? $lang("Все занятия", "All activities")
          : $lang("Выбрано", "Selected") + " · " + filter.length}<Icon
          name="down"
          size={15}
        />
      </summary>
      <div class="choices">
        <div class="inline">
          <button
            class="plain"
            onclick={() => {
              filter = null;
            }}
          >
            {$lang("Все", "All")}
          </button><button
            class="plain"
            onclick={() => {
              filter = [];
            }}
          >
            {$lang("Снять все", "Clear")}
          </button><button
            class="icon plain"
            aria-label={$lang("Закрыть", "Close")}
            onclick={() => (picker.open = false)}
          >
            <Icon name="close" />
          </button>
        </div>
        {#each all as s}<label>
            <input
              type="checkbox"
              checked={filter === null || filter.includes(s.id)}
              onchange={(e) => toggle(s.id, e.currentTarget.checked)}
            />{s.name}{s.archived ? $lang(" (архив)", " (archived)") : ""}
          </label>{/each}
      </div>
    </details>
    <select
      aria-label={$lang("Период", "Period")}
      bind:value={period}
      onchange={() => {
        detail = "";
      }}
    >
      {#each ["day", "week", "month", "year", "range"] as opt, i}<option
          value={opt}
        >
          {units[i]}
        </option>{/each}
    </select>
    {#if period !== "range"}
      <div class="dates">
        <button
          class="icon plain"
          aria-label={$lang("Назад", "Previous")}
          disabled={start <= minDay}
          onclick={() => move(-1)}
        >
          <Icon name="back" />
        </button>
        <input
          type="date"
          required
          aria-label={$lang("Дата", "Date")}
          min={minDay}
          max={today}
          value={day}
          onchange={(e) => {
            const value = dateValue(e.currentTarget, day);
            if (value) {
              detail = "";
              day = value;
              focusDay(day, false);
            }
          }}
        />
        <button
          class="icon plain"
          disabled={end >= today}
          aria-label={$lang("Вперёд", "Next")}
          onclick={() => move(1)}
        >
          <Icon name="next" />
        </button>
        <button class="plain" onclick={() => move(0)}>
          {$lang("Сегодня", "Today")}
        </button>
      </div>
    {:else}
      <input
        type="date"
        required
        aria-label={$lang("С", "From")}
        value={from}
        min={minDay}
        max={to}
        onchange={(e) => {
          const value = dateValue(e.currentTarget, from);
          if (value) {
            from = value;
            detail = "";
          }
        }}
      />
      <input
        type="date"
        required
        aria-label={$lang("По", "To")}
        value={to}
        min={from}
        max={today}
        onchange={(e) => {
          const value = dateValue(e.currentTarget, to);
          if (value) {
            to = value;
            detail = "";
          }
        }}
      />
    {/if}
  </div>
  <div class="heading">
    <div class="inline">
      <b class="digits sum">{duration(data.total)}</b><small>{caption}</small>
    </div>
    <span>
      {pretty.format(date(start))}{end === start
        ? ""
        : " — " + pretty.format(date(end))}
    </span>
  </div>
  {#if first !== fullFirst}
    <p class="muted">{$lang("График показывает последние 10 лет выбранного периода. Итог учитывает весь диапазон.", "The chart shows the last 10 years of the selected period. Totals include the full range.")}</p>
  {/if}
  <div class="graph">
    <div class="days">
      {#each [0, 1, 2, 3, 4, 5, 6] as i}<small>
          {i % 2 === 0
            ? date(shift(first, i)).toLocaleDateString(locale, {
                weekday: "short", timeZone: "UTC",
              })
            : ""}
        </small>{/each}
    </div>
    <div
      class="calendar"
      role="group"
      aria-label={$lang("Активность по дням", "Daily activity")}
    >
      {#each cells as d, i (d)}
        {const value = $derived(data.days.get(d) || 0)}
        {const text = $derived(
          pretty.format(date(d)) + " · " + duration(value),
        )}
        <button
          id={"d" + d}
          aria-label={text}
          tabindex={d === selected ? 0 : -1}
          title={text}
          disabled={d > today}
          data-level={intensity(value, cuts)}
          class={{ inrange: d >= start && d <= end, current: d === selected }}
          onfocus={() => (hint = text)}
          onblur={() => (hint = "")}
          onmouseenter={() => (hint = text)}
          onmouseleave={() => (hint = "")}
          onkeydown={(e) => key(e, d)}
          onclick={async () => {
            detail = d;
            await tick();
            document
              .getElementById("day-detail")
              ?.scrollIntoView({ block: "nearest" });
          }}
        >
          {#if i % 7 === 0 && d.slice(-2) <= "07" && i + 21 < cells.length}<small>
              {date(d).toLocaleDateString(locale, { month: "short", timeZone: "UTC" })}
            </small>{/if}
        </button>
      {/each}
    </div>
  </div>
  <div class="legend">
    <small>{hint}</small>
    <div
      title={$lang(
        "По активности всех занятий за показанные дни",
        "Based on all activities in the displayed days",
      )}
    >
      {$lang("Меньше", "Less")}
      {#each [0, 1, 2, 3, 4] as i}<i data-level={i}></i>{/each}
      {$lang("Больше", "More")}
    </div>
  </div>
  {#if !hasSessions}<p>
      {$lang(
        "Здесь появится время занятий.",
        "Your recorded time will appear here.",
      )}
    </p>
  {:else if filter?.length === 0}<button
      class="plain"
      onclick={() => {
        filter = null;
      }}
    >
      {$lang("Выбрать все занятия", "Select all activities")}
    </button>
  {:else}
    {#each all.filter((s) => filter === null || filter.includes(s.id)) as s}
      {const target = $derived(
        period === "day" ? s.daily : period === "week" ? s.weekly : 0,
      )}
      {const n = $derived(data.rows.get(s.id) || 0)}
      <div class="statrow">
        <span>{s.name}</span>{#if target}<progress
            aria-label={caption}
            max={target * 60000}
            value={n}
          ></progress><small>
            {duration(target * 60000).slice(0, -3)}
          </small>{/if}<b class="digits">{duration(n)}</b>
      </div>
    {/each}
  {/if}
  {#if detail}<div class="heading" id="day-detail">
      <h2>
        {pretty.format(date(detail))} · {duration(data.days.get(detail) || 0)}
      </h2>
      <button
        class="icon plain"
        aria-label={$lang("Закрыть", "Close")}
        onclick={() => {
          focusDay(detail);
          detail = "";
        }}
      >
        <Icon name="close" />
      </button>
    </div>
    {#each data.detail as s}<div class="statrow">
        {s.time}<span>
          {all.find((x) => x.id === s.subject)?.name}
          {s.recovered ? $lang("· восстановлено", "· recovered") : ""}
        </span><b class="digits">{duration(s.ms)}</b>
      </div>{/each}{/if}
</main>
