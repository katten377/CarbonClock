<script module lang="ts">
  // A native file chooser may outlive this settings view.
  let importing = $state(false);
  let exporting = $state(false);
</script>

<script lang="ts">
  import { preventDefault } from "svelte/legacy";

  import { onMount, onDestroy, tick } from "svelte";
  import { askConfirmation } from "./confirmation";
  import {
    clock,
    lang,
    cmd,
    update,
    error,
    themes,
    hhmm,
    localDay,
    countLabel,
    type Rule,
    type Prefs,
  } from "./lib";
  import Icon from "./Icon.svelte";
  import HotkeyPicker from "./HotkeyPicker.svelte";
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
  let editingSnapshot: string | null = null;
  type Slot = Pick<Rule, "start" | "end">;
  let slots = $state<Slot[]>([]);
  async function editor(r?: Rule) {
    editingSnapshot = r ? JSON.stringify(r) : null;
    draft = r
      ? { ...r, days: [...r.days] }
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
    if (editingSnapshot !== null && (index < 0 || JSON.stringify(next[index]) !== editingSnapshot)) {
      draft = null;
      error.set("changed");
      return;
    }
    if (editingSnapshot === null && index >= 0) { error.set("changed"); return; }
    next.splice(index < 0 ? next.length : index, index < 0 ? 0 : 1, ...entries);
    if ((await set("rules", next)) !== undefined) draft = null;
  }
  let info = $state("");
  let opacity = $state<number | null>(null);
  let saving = $state(false);
  function waitForSnapshot(version: number) {
    if (v.ver !== version) return Promise.resolve();
    return new Promise<void>((resolve) => {
      let off = () => {};
      let finished = false;
      const finish = () => {
        if (finished) return;
        finished = true;
        clearTimeout(timeout);
        off();
        resolve();
      };
      const timeout = setTimeout(finish, 1200);
      off = clock.subscribe((next) => {
        if (next?.ver !== version) queueMicrotask(finish);
      });
    });
  }
  async function set(key: keyof Prefs, value: unknown) {
    if (saving) {
      error.set("changed");
      return undefined;
    }
    saving = true;
    const version = v.ver;
    const hadChangedNotice = $error === "changed";
    try {
      const result = await update(v, { [key]: value });
      if (result !== undefined) {
        await waitForSnapshot(version);
        // Keep a new conflict visible if a second click raced this save.
        // Clear an older conflict only after a deliberate successful retry.
        if (hadChangedNotice && $error === "changed") error.set("");
      }
      return result;
    } finally {
      saving = false;
    }
  }
  async function setControl(input: HTMLInputElement | HTMLSelectElement, key: keyof Prefs, value: unknown) {
    if ((await set(key, value)) === undefined && input.isConnected) {
      if (input instanceof HTMLInputElement && input.type === "checkbox")
        input.checked = !!p[key];
      else input.value = String(p[key]);
    }
  }
  function number(input: HTMLInputElement, key: keyof Prefs) {
    if (!input.checkValidity()) {
      input.value = String(p[key]);
      error.set("invalidValue");
      return;
    }
    return setControl(input, key, input.valueAsNumber);
  }
  async function removeRule(rule: Rule) {
    const id = rule.id;
    const snapshot = JSON.stringify(rule);
    if (
      !(await askConfirmation({
        title: $lang("Удалить исключение?", "Delete exception?"),
        message: rule.name
          ? $lang("Исключение «", "The exception “") +
            rule.name +
            $lang(
              "» будет удалено из расписания.",
              "” will be removed from the schedule.",
            )
          : $lang(
              "Этот интервал будет удалён из расписания. Напоминания о перерывах снова смогут срабатывать в это время.",
              "This interval will be removed. Break reminders can run during these hours again.",
            ),
        accept: $lang("Удалить", "Delete"),
        cancel: $lang("Отмена", "Cancel"),
      }))
    )
      return;
    if (!p.rules.some((r) => r.id === id && JSON.stringify(r) === snapshot)) {
      error.set("changed");
      return;
    }
    await set(
      "rules",
      p.rules.filter((r) => r.id !== id),
    );
  }
  async function changeRule(r: Rule, input: HTMLInputElement) {
    if ((await set("rules", p.rules.map((x) => (x.id === r.id ? r : x)))) === undefined && input.isConnected)
      input.checked = !!p.rules.find((x) => x.id === r.id)?.enabled;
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
  let alive = true;
  onDestroy(() => {
    alive = false;
  });
  async function restore() {
    if (importing || exporting) return;
    importing = true;
    try {
      const b = (await cmd("import")) as {
        date: number;
        count: number;
        subjects: number;
        token: string;
      } | null;
      if (!b) return;
      if (typeof b.token !== "string" || !b.token) {
        error.set("invalid");
        return;
      }
      const consent = { token: b.token };
      if (!alive) {
        await cmd("cancelImport", consent);
        return;
      }
      const label =
        new Date(b.date).toLocaleString(v.ru ? "ru-RU" : "en-GB") +
        " · " +
        countLabel(b.count, v.ru, ["сессия", "сессии", "сессий"], ["session", "sessions"]) +
        " · " +
        countLabel(b.subjects, v.ru, ["занятие", "занятия", "занятий"], ["activity", "activities"]);
      const accepted = await askConfirmation({
        title: $lang("Восстановить резервную копию?", "Restore a backup?"),
        message:
          label +
          "\n" +
          $lang(
            "Локальная история и настройки будут заменены. Текущие данные сохранятся в отдельном файле.",
            "Local history and settings will be replaced. A safety copy will be saved.",
          ),
        accept: $lang("Восстановить", "Restore"),
        cancel: $lang("Отмена", "Cancel"),
      });
      if (!accepted || !alive || (await cmd("restore", consent)) === undefined)
        await cmd("cancelImport", consent);
    } finally {
      importing = false;
    }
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
      disabled={saving}
      onchange={(e) => setControl(e.currentTarget, key, e.currentTarget.checked)}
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
      disabled={saving}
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
          disabled={saving}
          onchange={async (e) => {
            const input = e.currentTarget;
            if ((await set("muted", !input.checked)) === undefined && input.isConnected) input.checked = !p.muted;
          }}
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
        <small>
          {$lang(
            "После полного отдыха занятие продолжится автоматически, если в последнюю минуту был ввод. Иначе продолжите его вручную.",
            "After a full break, activity resumes automatically only if there was input in the last minute. Otherwise resume manually.",
          )}
        </small>
      {/if}
    </section>
    <section id="eyes">
      <h2 tabindex="-1">{labels[1]}</h2>
      {@render toggle(
        "eyes",
        $lang("Включить защиту глаз", "Enable eye protection"),
      )}<small>
        {$lang(
          "Считает время при включённом и разблокированном экране, даже без занятия и ввода.",
          "Counts time while the screen is on and unlocked, even without an activity or input.",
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
            disabled={saving}
            aria-label={$lang("Включить исключение", "Enable exception")}
            onchange={(e) => changeRule({ ...rule, enabled: e.currentTarget.checked }, e.currentTarget)}
          />
          <button
            class="icon plain"
            aria-label={$lang("Удалить", "Delete")}
            disabled={saving}
            onclick={() => removeRule(rule)}
          >
            <Icon name="close" />
          </button>
        </div>
      {/each}
      {#if draft}
        <form
          class="rule-editor"
          oninvalidcapture={(e) => {
            e.preventDefault();
            error.set("invalidValue");
            (e.target as HTMLElement)?.focus();
          }}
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
              disabled={saving || (!draft.date && !draft.days.length) ||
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
          disabled={saving}
          oninput={(e) => (opacity = e.currentTarget.valueAsNumber)}
          onchange={async (e) => {
            await setControl(e.currentTarget, "opacity", e.currentTarget.valueAsNumber);
            opacity = null;
          }}
        /><output>{opacity ?? p.opacity}%</output>
      </label>

      <HotkeyPicker value={p.hotkey} disabled={saving} commit={(chord) => set("hotkey", chord)} />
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
              disabled={saving}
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
          disabled={saving}
          onchange={(e) => setControl(e.currentTarget, "theme", e.currentTarget.value)}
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
          disabled={saving}
          onchange={(e) => setControl(e.currentTarget, "accent", e.currentTarget.value)}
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
          disabled={v.qa || saving}
          checked={v.startup}
          onchange={async (e) => {
            const input = e.currentTarget;
            if ((await cmd("startup", { enabled: input.checked })) === undefined && input.isConnected)
              input.checked = v.startup;
          }}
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
      <p>
        {$lang(
          "История, занятия и настройки хранятся на этом компьютере. Сохраните JSON-копию в удобном месте, чтобы перенести данные или восстановиться после переустановки.",
          "History, activities and settings are stored on this computer. Save a JSON backup to transfer your data or restore it after reinstalling.",
        )}
      </p>
      <div class="inline">
        <button
          disabled={exporting || importing}
          onclick={async () => {
            if (exporting || importing) return;
            exporting = true;
            info = "";
            try {
              const result = await cmd("export") as {durableOnly: boolean} | null | undefined;
              if (result && alive) {
                info = result.durableOnly
                  ? $lang("Сохранена последняя успешно записанная история", "Last successfully saved history exported")
                  : $lang("Копия сохранена", "Backup saved");
                await tick();
                if (alive) document.querySelector("#copies .notice-inline")?.scrollIntoView({block: "nearest"});
              }
            } finally {
              exporting = false;
            }
          }}
        >
          {$lang("Сохранить в файл", "Export backup")}
        </button><button
          disabled={!!v.current || !!v.rest || importing || exporting}
          onclick={restore}
        >
          {$lang("Восстановить из файла", "Import backup")}
        </button>
      </div>
      {#if info}<div class="notice-inline" role="status">
          <Icon name="check" size={16} /><span>{info}</span>
        </div>{/if}
    </section>
  </div>
</main>
