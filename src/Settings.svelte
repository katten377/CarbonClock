<script lang="ts">
  import { preventDefault } from "svelte/legacy";

  import { onMount, tick } from "svelte";
  import {
    clock,
    lang,
    cmd,
    update,
    themes,
    hhmm,
    localDay,
    type Rule,
    type Prefs,
  } from "./lib";
  import Icon from "./Icon.svelte";
  import Cloud from "./Cloud.svelte";
  interface Props {
    section?: string;
  }

  let { section = "" }: Props = $props();
  let v = $derived($clock);
  let p = $derived(v.profile.prefs);
  let days = $derived(
    $lang("Пн Вт Ср Чт Пт Сб Вс", "Mon Tue Wed Thu Fri Sat Sun").split(" "),
  );
  let labels = $derived(
    $lang(
      "Таймер|Защита глаз|Расписание|Мини-режим|Внешний вид|Запуск и трей|Резервные копии",
      "Timer|Eye protection|Schedule|Mini timer|Appearance|Startup and tray|Backups",
    ).split("|"),
  );
  const ids = [
    "timer",
    "eyes",
    "schedule",
    "mini",
    "theme",
    "startup",
    "copies",
  ];
  let draft: Rule | null = $state(null);
  type Slot = Pick<Rule, "start" | "end">;
  let slots = $state<Slot[]>([]);
  async function editor(r?: Rule) {
    draft = r
      ? { ...r }
      : {
          id: crypto.randomUUID(),
          name: "",
          days: [],
          start: 1080,
          end: 1170,
          enabled: true,
        };
    slots = [{ start: draft.start, end: draft.end }];
    await tick();
    document
      .querySelector(".rule-editor")
      ?.scrollIntoView({ block: "nearest" });
  }
  async function saveRules(rule: Rule) {
    const entries = slots.map((slot, i) => ({
      ...rule,
      ...slot,
      id: i ? crypto.randomUUID() : rule.id,
    }));
    const next = p.rules.slice();
    const index = next.findIndex((r) => r.id === rule.id);
    next.splice(index < 0 ? next.length : index, index < 0 ? 0 : 1, ...entries);
    if ((await set("rules", next)) !== undefined) draft = null;
  }
  let info = $state("");
  let opacity = $state<number | null>(null);
  function set(key: keyof Prefs, value: unknown) {
    return update(v, { [key]: value });
  }
  function number(input: HTMLInputElement, key: keyof Prefs) {
    if (!input.reportValidity()) {
      input.value = String(p[key]);
      return;
    }
    set(key, input.valueAsNumber);
  }
  function changeRule(r: Rule) {
    return set(
      "rules",
      p.rules.map((x) => (x.id === r.id ? r : x)),
    );
  }
  function minutes(input: string) {
    const [h, m] = input.split(":").map(Number);
    return h * 60 + m;
  }
  let current = $state("timer");
  function jump(id: string) {
    const section = document.getElementById(id);
    section?.scrollIntoView({ block: "start" });
    section?.querySelector("h2")?.focus({ preventScroll: true });
    current = id;
  }
  function track(node: HTMLElement) {
    const top = node.getBoundingClientRect().top + 26;
    current =
      node.scrollHeight - node.scrollTop - node.clientHeight < 2
        ? "copies"
        : (ids
            .filter(
              (id) =>
                (document.getElementById(id)?.getBoundingClientRect().top ??
                  Infinity) <= top,
            )
            .at(-1) ?? "timer");
  }
  async function restore() {
    const b = (await cmd("import")) as {
      date: number;
      count: number;
      subjects: number;
    } | null;
    if (!b) return;
    const label =
      new Date(b.date).toLocaleString(v.ru ? "ru-RU" : "en-GB") +
      " · " +
      b.count +
      $lang(" сессий", " sessions");
    if (
      confirm(
        label +
          "\n" +
          $lang(
            "Заменить локальную историю и настройки? Текущие данные сохранятся в отдельной копии.",
            "Replace local history and settings? A safety copy will be saved.",
          ),
      )
    )
      await cmd("restore");
    else await cmd("cancelImport");
  }
  onMount(() => {
    if (section) jump(section);
  });
</script>

{#snippet toggle(key: keyof Prefs, text: string)}
  <label class="setting">
    <span>{text}</span><input
      type="checkbox"
      checked={!!p[key]}
      onchange={(e) => set(key, e.currentTarget.checked)}
    />
  </label>
{/snippet}
{#snippet numeric(key: keyof Prefs, text: string, min: number, max: number)}
  <label class="setting">
    <span>{text}</span><input
      required
      type="number"
      {min}
      {max}
      value={Number(p[key])}
      onchange={(e) => number(e.currentTarget, key)}
    />
  </label>
{/snippet}
<main class="settings">
  <aside>
    {#each labels as label, i}<button
        class={["plain", { active: current === ids[i] }]}
        aria-current={current === ids[i] ? "location" : undefined}
        onclick={() => jump(ids[i])}
      >
        {label}
      </button>{/each}
  </aside>
  <div class="scroll panes" onscroll={(e) => track(e.currentTarget)}>
    <section id="timer">
      <h2 tabindex="-1">{labels[0]}</h2>
      <label class="setting">
        {$lang("Все перерывы", "All breaks")}<input
          type="checkbox"
          checked={!p.muted}
          onchange={() => cmd("mute")}
        />
      </label>
      {@render toggle("pomo", $lang("Помодоро", "Pomodoro"))}
      {#if p.pomo}
        {#if p.eyes}
          {@render toggle(
            "sync_breaks",
            $lang("Совмещать с отдыхом для глаз", "Combine with eye breaks"),
          )}
          <small>
            {$lang(
              "Если до перерыва Pomodoro осталось не больше 5 минут, отдых для глаз начнётся вместе с ним. Более ранние напоминания сохраняются.",
              "When a Pomodoro break is at most 5 minutes away, eye rest waits for it. Earlier reminders stay on schedule.",
            )}
          </small>
        {/if}
        {@render numeric("work", $lang("Работа, мин", "Work, min"), 1, 240)}
        {@render numeric(
          "short",
          $lang("Короткий отдых, мин", "Short break, min"),
          1,
          120,
        )}
        {@render numeric(
          "long",
          $lang("Длинный отдых, мин", "Long break, min"),
          1,
          120,
        )}
        {@render numeric(
          "cycles",
          $lang("Интервалов до длинного отдыха", "Intervals before long break"),
          1,
          20,
        )}
      {/if}
      {#if p.eyes || p.pomo}
        {@render toggle(
          "auto_resume",
          $lang(
            "Продолжать занятие после отдыха",
            "Resume activity after a break",
          ),
        )}
      {/if}
    </section>
    <section id="eyes">
      <h2 tabindex="-1">{labels[1]}</h2>
      {@render toggle(
        "eyes",
        $lang("Включить защиту глаз", "Enable eye protection"),
      )}<small>
        {$lang(
          "Работает и без запущенного таймера.",
          "Also works when the timer is stopped.",
        )}
      </small>
      {#if p.eyes}
        {@render numeric(
          "interval",
          $lang("Время за экраном, мин", "Screen time, min"),
          1,
          240,
        )}
        {@render numeric("seconds", $lang("Отдых, с", "Break, sec"), 5, 600)}
        {@render toggle(
          "show_end",
          $lang(
            "Показывать кнопку «Закончить отдых»",
            "Show “End break” button",
          ),
        )}
        <small>
          {$lang(
            "Для выхода удерживайте Esc 3 секунды. Полоска покажет, сколько осталось.",
            "Hold Esc for 3 seconds to exit. A progress bar shows the time left.",
          )}
        </small>
      {/if}
    </section>
    <section id="schedule">
      <h2 tabindex="-1">{labels[2]}</h2>
      <p>
        {$lang(
          "В эти часы экран остаётся свободным, а занятие продолжается.",
          "During these hours the screen stays clear and time tracking continues.",
        )}
      </p>
      {#each p.rules as rule (rule.id)}
        <div class="setting">
          <button class="plain rule" onclick={() => editor(rule)}>
            <span>
              {rule.name}
              {hhmm(rule.start)}–{hhmm(rule.end)}{rule.end < rule.start
                ? " (+1)"
                : ""}
            </span><small>
              {rule.date
                ? new Date(rule.date + "T12:00").toLocaleDateString(
                    v.ru ? "ru-RU" : "en-GB",
                    { day: "numeric", month: "long", year: "numeric" },
                  )
                : rule.days.map((i) => days[i]).join(" ")}
            </small>
          </button>
          <input
            type="checkbox"
            checked={rule.enabled}
            aria-label={$lang("Включить исключение", "Enable exception")}
            onchange={() => changeRule({ ...rule, enabled: !rule.enabled })}
          />
          <button
            class="icon plain"
            aria-label={$lang("Удалить", "Delete")}
            onclick={() => {
              if (confirm($lang("Удалить исключение?", "Delete exception?")))
                set(
                  "rules",
                  p.rules.filter((x) => x.id !== rule.id),
                );
            }}
          >
            <Icon name="close" />
          </button>
        </div>
      {/each}
      {#if draft}
        <form
          class="rule-editor"
          onsubmit={preventDefault(async () => {
            if (draft) await saveRules(draft);
          })}
        >
          <input
            aria-label={$lang("Название", "Name")}
            maxlength="120"
            placeholder={$lang("Название, необязательно", "Optional name")}
            bind:value={draft.name}
          />
          <div class="inline">
            <button
              type="button"
              aria-pressed={draft.date === undefined}
              class={{ active: draft.date === undefined }}
              onclick={() => {
                if (draft) draft.date = undefined;
              }}
            >
              {$lang("По дням недели", "Weekly")}
            </button>
            <button
              type="button"
              aria-pressed={draft.date !== undefined}
              class={{ active: draft.date !== undefined }}
              onclick={() => {
                if (draft) {
                  draft.date ??= localDay();
                  draft.days = [];
                }
              }}
            >
              {$lang("На дату", "Specific date")}
            </button>
          </div>
          {#if draft.date !== undefined}
            <label>
              {$lang("Дата", "Date")}<input
                type="date"
                min="0001-01-01"
                max="9999-12-31"
                required
                bind:value={draft.date}
              />
            </label>
          {:else}
            <div class="inline weekdays">
              {#each days as name, i}<button
                  type="button"
                  class={{ active: draft.days.includes(i) }}
                  aria-pressed={draft.days.includes(i)}
                  onclick={() => {
                    if (draft)
                      draft.days = draft.days.includes(i)
                        ? draft.days.filter((j) => j !== i)
                        : [...draft.days, i].sort();
                  }}
                >
                  {name}
                </button>{/each}
            </div>
          {/if}
          {#each slots as slot, i (slot)}
            <div class="inline interval">
              {#each ["start", "end"] as k, i}
                {const key = $derived(k as "start" | "end")}
                <label>
                  {i ? $lang("До", "To") : $lang("С", "From")}<input
                    type="time"
                    required
                    value={hhmm(slot[key])}
                    onchange={(e) => {
                      if (e.currentTarget.value)
                        slot[key] = minutes(e.currentTarget.value);
                    }}
                  />
                </label>
              {/each}
              {#if slots.length > 1}<button
                  type="button"
                  class="icon"
                  aria-label={$lang("Убрать интервал", "Remove interval")}
                  onclick={() => slots.splice(i, 1)}
                >
                  <Icon name="close" />
                </button>{/if}
            </div>
            {#if slot.end < slot.start}<small>
                {$lang("Окончание на следующий день", "Ends the next day")}
              </small>{:else if slot.end === slot.start}<small>
                {$lang(
                  "Выберите разное время начала и конца",
                  "Start and end must differ",
                )}
              </small>{/if}
          {/each}
          <button
            class="plain more-time"
            type="button"
            onclick={async () => {
              const start = (slots[slots.length - 1].end + 30) % 1440;
              slots.push({ start, end: (start + 60) % 1440 });
              await tick();
              document
                .querySelector(".rule-editor .actions")
                ?.scrollIntoView({ block: "nearest" });
            }}
          >
            <Icon name="plus" />{$lang("Ещё интервал", "Add another time")}
          </button>
          <div class="actions">
            <button type="button" onclick={() => (draft = null)}>
              {$lang("Отмена", "Cancel")}
            </button><button
              class="primary"
              disabled={(!draft.date && !draft.days.length) ||
                slots.some((x) => x.start === x.end)}
            >
              {$lang("Сохранить", "Save")}
            </button>
          </div>
        </form>
      {:else}<button class="plain" onclick={() => editor()}>
          <Icon name="plus" />{$lang("Добавить интервал", "Add time")}
        </button>{/if}
    </section>
    <section id="mini">
      <h2 tabindex="-1">{labels[3]}</h2>
      {@render toggle("title", $lang("Название занятия", "Activity name"))}
      <label class="setting">
        {$lang("Непрозрачность фона", "Background opacity")}
        <input
          type="range"
          min="0"
          max="100"
          value={opacity ?? p.opacity}
          oninput={(e) => (opacity = e.currentTarget.valueAsNumber)}
          onchange={async (e) => {
            await set("opacity", e.currentTarget.valueAsNumber);
            opacity = null;
          }}
        /><output>{opacity ?? p.opacity}%</output>
      </label>

      <label class="setting">
        {$lang("Клавиши пропуска кликов", "Click-through shortcut")}<span>
          Ctrl + Alt +
        </span><select
          value={p.hotkey}
          onchange={(e) => set("hotkey", e.currentTarget.value)}
        >
          {#each "ABCDEFGHIJKLMNOPQRSTUVWXYZ".split("") as letter}<option>
              {letter}
            </option>{/each}
        </select>
      </label>
      <button onclick={() => cmd("reset")}>
        {$lang("Вернуть окно на экран", "Reset window position")}
      </button>
    </section>
    <section id="theme">
      <h2 tabindex="-1">{labels[4]}</h2>
      <div class="setting">
        <span>{$lang("Язык интерфейса", "Interface language")}</span>
        <div class="inline">
          {#each ["auto", "ru", "en"] as code, i}
            <button
              class={["language", { active: p.lang === code }]}
              aria-pressed={p.lang === code}
              onclick={() => set("lang", code)}
            >
              {[$lang("Системный", "System"), "Русский", "English"][i]}
            </button>
          {/each}
        </div>
      </div>
      <label class="setting">
        {$lang("Тема", "Theme")}<select
          value={p.theme}
          onchange={(e) => set("theme", e.currentTarget.value)}
        >
          <option value="system">{$lang("Системная", "System")}</option><option
            value="light"
          >
            {$lang("Светлая", "Light")}
          </option><option value="dark">{$lang("Тёмная", "Dark")}</option>
        </select>
      </label>
      <label class="setting">
        {$lang("Акцент", "Accent")}<select
          value={p.accent}
          onchange={(e) => set("accent", e.currentTarget.value)}
        >
          {#each themes as theme, i}<option value={theme}>
              {$lang(
                ["Янтарь", "Туман", "Сталь", "Кирпич", "Мята"][i],
                theme[0].toUpperCase() + theme.slice(1),
              )}
            </option>{/each}
        </select>
      </label>
    </section>
    <section id="startup">
      <h2 tabindex="-1">{labels[5]}</h2>
      <label class="setting">
        {$lang("Запускать при входе в систему", "Start at login")}<input
          type="checkbox"
          disabled={v.qa}
          checked={v.startup}
          onchange={(e) => cmd("startup", { enabled: e.currentTarget.checked })}
        />
      </label>
      <p>
        {$lang(
          "При закрытии окна CarbonClock продолжает работать в трее.",
          "Closing the window keeps CarbonClock running in the tray.",
        )}
      </p>
      <button onclick={() => cmd("exit")}>
        {$lang("Выйти из CarbonClock", "Exit CarbonClock")}
      </button>
    </section>
    <section id="copies">
      <h2 tabindex="-1">{labels[6]}</h2>
      <div class="inline">
        <button
          onclick={async () => {
            if (await cmd("export"))
              info = $lang("Копия сохранена", "Backup saved");
          }}
        >
          {$lang("Сохранить в файл", "Export backup")}
        </button><button disabled={!!v.current || !!v.rest} onclick={restore}>
          {$lang("Восстановить из файла", "Import backup")}
        </button>
      </div>
      <small role="status">{info}</small>
      <Cloud />
    </section>
  </div>
</main>
