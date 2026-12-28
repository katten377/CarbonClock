<script lang="ts">
  import { clock, cmd, lang } from "./lib";
  let c = $derived($clock.cloud);
  function act(action: string, id = "") {
    cmd("cloud", { action, id });
  }
</script>

<h3>Google Drive</h3>
{#if !c?.configured}
  <p>
    {$lang(
      "Для входа нужен файл настройки Google OAuth. Локальные копии доступны без аккаунта.",
      "Google sign-in requires an OAuth configuration file. Local backups work without an account.",
    )}
  </p>
{:else}
  {#if c.busy}<p>
      {$lang("Подключение к Google Drive…", "Connecting to Google Drive…")}
    </p>{/if}
  {#if c.error}<p class="danger">
      {$lang(
        "Проверьте подключение и доступ к Google Drive. Локальные данные сохранены.",
        "Check your network and Google Drive permissions. Your local data is safe.",
      )}
    </p>{/if}
  {#if c.last}<p>
      {$lang("Последняя копия", "Last backup")} · {new Date(
        c.last,
      ).toLocaleString($clock.ru ? "ru-RU" : "en-GB")}
    </p>{/if}
  {#if c.connected}
    {#if c.conflict}<p>
        {$lang(
          "Найдены другие данные. Выберите копию или сохраните свои данные отдельно.",
          "Other data found. Restore a backup or save a separate copy.",
        )}
      </p>{/if}
    <div class="inline">
      <button
        disabled={c.busy}
        onclick={() => act(c.conflict ? "separate" : "upload")}
      >
        {c.conflict
          ? $lang("Сохранить отдельно", "Save separately")
          : $lang("Создать копию", "Back up now")}
      </button>
      <button disabled={c.busy} onclick={() => act("list")}>
        {$lang("Обновить", "Refresh")}
      </button><button onclick={() => act("logout")}>
        {$lang("Выйти из Google", "Sign out")}
      </button>
    </div>
    {#each c.files as file}
      <div class="setting">
        <span>
          {new Date(file.created).toLocaleString($clock.ru ? "ru-RU" : "en-GB")} ·
          {Math.ceil(file.size / 1024)}
          {$lang("КБ", "KB")}
        </span>
        <button
          disabled={!!$clock.current || !!$clock.rest || c.busy}
          onclick={() => {
            if (
              confirm(
                $lang(
                  "Заменить локальные данные этой копией?",
                  "Replace local data with this backup?",
                ),
              )
            )
              act("restore", file.id);
          }}
        >
          {$lang("Восстановить", "Restore")}
        </button>
        <button
          class="plain danger"
          disabled={c.busy}
          onclick={() => {
            if (
              confirm(
                $lang(
                  "Навсегда удалить эту копию из Google Drive?",
                  "Permanently delete this backup from Google Drive?",
                ),
              )
            )
              act("delete", file.id);
          }}
        >
          {$lang("Удалить", "Delete")}
        </button>
      </div>
    {/each}
  {:else}<button disabled={c.busy} onclick={() => act("login")}>
      {$lang("Войти и включить резервирование", "Sign in and enable backups")}
    </button>{/if}
{/if}
