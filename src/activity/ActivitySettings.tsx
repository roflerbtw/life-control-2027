import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { FolderOpen, Trash2 } from "lucide-react";
import { Button, Modal, Panel } from "../components";
import { loadCatalog } from "../planner/model";
import type { Category as PlannerCategory } from "../planner/model";
import { kinds } from "../system/model";
import type { Kind } from "../system/model";
import { clear, pick, roles, save, state } from "./model";
import type { ActivityState, Config, Role } from "./model";

const states = {
  active: "Активно",
  background: "В фоне",
  idle: "Бездействие",
  closed: "Закрыто",
} as const;

export default function ActivitySettings({
  onReminders,
}: {
  onReminders: () => void;
}) {
  const [snapshot, setSnapshot] = useState<ActivityState>();
  const [draft, setDraft] = useState<Config>();
  const [schedule, setSchedule] = useState<PlannerCategory[]>([]);
  const [appName, setAppName] = useState("");
  const [appCategory, setAppCategory] = useState("");
  const [excluded, setExcluded] = useState("");
  const [category, setCategory] = useState("");
  const [autoGame, setAutoGame] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const [error, setError] = useState("");

  function apply(value: ActivityState) {
    setSnapshot(value);
    setDraft(value.config);
    setAutoGame(value.automatic_game_active);
  }

  useEffect(() => {
    let active = true;
    void state()
      .then((value) => {
        if (active) apply(value);
      })
      .catch((cause) => {
        if (active) setError(String(cause));
      });
    void loadCatalog()
      .then((value) => {
        if (active) setSchedule(value.categories);
      })
      .catch((cause) => {
        if (active) setError(String(cause));
      });
    const unsubscribe = listen<boolean>("activity-game", (event) => {
      if (active) setAutoGame(event.payload);
    });
    return () => {
      active = false;
      void unsubscribe.then((stop) => stop()).catch(() => undefined);
    };
  }, []);

  async function perform(action: () => Promise<void>) {
    setBusy(true);
    setError("");
    setMessage("");
    try {
      await action();
    } catch (cause) {
      setError(String(cause));
    } finally {
      setBusy(false);
    }
  }

  function update(patch: Partial<Config>) {
    setDraft((current) => current && { ...current, ...patch });
    setMessage("");
  }

  if (!draft || !snapshot) {
    return (
      <Panel title="Мониторинг активности">
        {error ? (
          <p role="alert">{error}</p>
        ) : (
          <p role="status">Загружаем настройки…</p>
        )}
        {error && (
          <Button
            disabled={busy}
            onClick={() => void perform(async () => apply(await state()))}
          >
            Повторить
          </Button>
        )}
      </Panel>
    );
  }
  const dirty = JSON.stringify(draft) !== JSON.stringify(snapshot.config);
  const live = new Map(
    snapshot.applications.map((app) => [app.executable, app.state]),
  );
  const categoryName = draft.categories.some(({ name }) => name === appCategory)
    ? appCategory
    : (draft.categories[0]?.name ?? "");

  return (
    <div className="activity-stack">
      <Panel title="Мониторинг активности" className="activity-settings">
        <p className="activity-state" data-recording={snapshot.config.enabled}>
          {snapshot.config.enabled
            ? "Мониторинг включён"
            : "Мониторинг выключен"}
        </p>
        <p className="muted">
          Учитывается время активного окна и бездействия. Названия сохраняются
          только для выбранных приложений. Данные остаются на этом устройстве.
        </p>
        <label className="activity-check">
          <input
            type="checkbox"
            checked={draft.enabled}
            onChange={(e) => update({ enabled: e.target.checked })}
          />
          Включить мониторинг активности
        </label>
        <label className="activity-field">
          Порог бездействия, с
          <input
            type="number"
            min={15}
            max={3600}
            value={Number.isNaN(draft.idle_seconds) ? "" : draft.idle_seconds}
            onChange={(e) => update({ idle_seconds: e.target.valueAsNumber })}
          />
        </label>
        <Button
          variant="primary"
          disabled={busy || !dirty}
          onClick={() =>
            void perform(async () => {
              apply(await save(draft));
              setMessage("Настройки сохранены");
            })
          }
        >
          Сохранить настройки
        </Button>
        {error && (
          <p role="alert" className="form-error">
            {error}
          </p>
        )}
        {message && <p role="status">{message}</p>}
      </Panel>

      <Panel title="Приложения" className="activity-settings">
        <form
          className="activity-fields"
          onSubmit={(e) => {
            e.preventDefault();
            const executable = appName.trim().toLowerCase();
            if (!executable || !categoryName) return;
            if (draft.apps.some((app) => app.executable === executable)) {
              setError("Это приложение уже добавлено");
              return;
            }
            update({
              apps: [...draft.apps, { executable, category: categoryName }],
            });
            setAppName("");
            setError("");
          }}
        >
          <label className="activity-field">
            Имя файла .exe
            <input
              value={appName}
              onChange={(e) => setAppName(e.target.value)}
              maxLength={128}
              required
              placeholder="program.exe"
            />
          </label>
          <label className="activity-field">
            Категория приложения
            <select
              value={categoryName}
              onChange={(e) => setAppCategory(e.target.value)}
            >
              {draft.categories.map(({ name }) => (
                <option key={name}>{name}</option>
              ))}
            </select>
          </label>
          <Button
            type="button"
            icon={FolderOpen}
            disabled={busy}
            onClick={() =>
              void perform(async () => {
                const filename = await pick();
                if (filename) setAppName(filename);
              })
            }
          >
            Выбрать файл
          </Button>
          <Button type="submit" disabled={!categoryName || busy}>
            Добавить приложение
          </Button>
        </form>
        {draft.apps.length > 0 && (
          <ul className="activity-list">
            {draft.apps.map((app) => (
              <li key={app.executable}>
                <span>
                  <strong>{app.executable}</strong>
                  <small>
                    {draft.exclusions.includes(app.executable)
                      ? "Исключено"
                      : live.has(app.executable)
                        ? states[live.get(app.executable)!]
                        : "Без замера"}
                  </small>
                </span>
                <select
                  aria-label={"Категория для " + app.executable}
                  value={app.category}
                  onChange={(e) =>
                    update({
                      apps: draft.apps.map((item) =>
                        item === app
                          ? { ...item, category: e.target.value }
                          : item,
                      ),
                    })
                  }
                >
                  {draft.categories.map(({ name }) => (
                    <option key={name}>{name}</option>
                  ))}
                </select>
                <Button
                  type="button"
                  variant="ghost"
                  aria-label={"Убрать " + app.executable}
                  onClick={() =>
                    update({ apps: draft.apps.filter((item) => item !== app) })
                  }
                >
                  Убрать
                </Button>
              </li>
            ))}
          </ul>
        )}
        {snapshot.config.enabled && draft.apps.length > 0 && (
          <Button
            disabled={busy}
            onClick={() =>
              void perform(async () => {
                const latest = await state();
                setSnapshot(latest);
                setAutoGame(latest.automatic_game_active);
              })
            }
          >
            Обновить состояния
          </Button>
        )}
      </Panel>

      <Panel title="Категории" className="activity-settings">
        <form
          className="activity-fields"
          onSubmit={(e) => {
            e.preventDefault();
            const name = category.trim();
            if (!name) return;
            if (
              draft.categories.some(
                (item) => item.name.toLowerCase() === name.toLowerCase(),
              )
            ) {
              setError("Категория уже существует");
              return;
            }
            update({
              categories: [
                ...draft.categories,
                { name, role: "other", schedule_category: null },
              ],
            });
            setCategory("");
            setError("");
          }}
        >
          <label className="activity-field">
            Новая категория
            <input
              value={category}
              maxLength={64}
              required
              onChange={(e) => setCategory(e.target.value)}
            />
          </label>
          <Button type="submit">Добавить категорию</Button>
        </form>
        <ul className="activity-list">
          {draft.categories.map((item) => {
            const used = draft.apps.some((app) => app.category === item.name);
            return (
              <li key={item.name}>
                <strong>{item.name}</strong>
                <label className="activity-field">
                  Вид времени
                  <select
                    aria-label={"Вид времени для " + item.name}
                    value={item.role}
                    onChange={(e) =>
                      update({
                        categories: draft.categories.map((row) =>
                          row === item
                            ? { ...row, role: e.target.value as Role }
                            : row,
                        ),
                      })
                    }
                  >
                    {Object.entries(roles).map(([role, label]) => (
                      <option value={role} key={role}>
                        {label}
                      </option>
                    ))}
                  </select>
                </label>
                <label className="activity-field">
                  Категория расписания
                  <select
                    aria-label={"Категория расписания для " + item.name}
                    value={item.schedule_category ?? ""}
                    onChange={(e) =>
                      update({
                        categories: draft.categories.map((row) =>
                          row === item
                            ? {
                                ...row,
                                schedule_category: e.target.value || null,
                              }
                            : row,
                        ),
                      })
                    }
                  >
                    <option value="">Без связи</option>
                    {item.schedule_category &&
                      !schedule.some(
                        ({ id }) => id === item.schedule_category,
                      ) && (
                        <option value={item.schedule_category}>
                          Категория недоступна
                        </option>
                      )}
                    {schedule.map(({ id, name }) => (
                      <option key={id} value={id}>
                        {name}
                      </option>
                    ))}
                  </select>
                </label>
                <Button
                  variant="ghost"
                  disabled={used}
                  title={
                    used ? "Сначала измени категорию приложения" : undefined
                  }
                  aria-label={"Убрать категорию " + item.name}
                  onClick={() =>
                    update({
                      categories: draft.categories.filter(
                        (row) => row !== item,
                      ),
                    })
                  }
                >
                  Убрать
                </Button>
              </li>
            );
          })}
        </ul>
      </Panel>

      <Panel title="Исключения" className="activity-settings">
        <form
          className="activity-fields"
          onSubmit={(e) => {
            e.preventDefault();
            const name = excluded.trim().toLowerCase();
            if (!name || draft.exclusions.includes(name)) return;
            update({ exclusions: [...draft.exclusions, name] });
            setExcluded("");
          }}
        >
          <label className="activity-field">
            Имя исключения .exe
            <input
              value={excluded}
              maxLength={128}
              required
              onChange={(e) => setExcluded(e.target.value)}
            />
          </label>
          <Button type="submit">Добавить исключение</Button>
        </form>
        {draft.exclusions.length > 0 && (
          <ul className="activity-list">
            {draft.exclusions.map((name) => (
              <li key={name}>
                <strong>{name}</strong>
                <Button
                  variant="ghost"
                  aria-label={"Убрать исключение " + name}
                  onClick={() =>
                    update({
                      exclusions: draft.exclusions.filter(
                        (item) => item !== name,
                      ),
                    })
                  }
                >
                  Убрать
                </Button>
              </li>
            ))}
          </ul>
        )}
      </Panel>

      <Panel title="Автоматический игровой режим" className="activity-settings">
        <label className="activity-check">
          <input
            type="checkbox"
            checked={draft.auto_game}
            onChange={(e) => update({ auto_game: e.target.checked })}
          />
          Включать игровой режим при запуске выбранной игры
        </label>
        <p className="muted">
          Выбери тип «Игры» для нужного приложения. Автоматический режим
          доступен при включённом мониторинге.
        </p>
        {autoGame && (
          <p role="status" className="activity-state" data-recording="true">
            Игровой режим включён автоматически
          </p>
        )}
        <fieldset className="activity-alerts">
          <legend>Разрешённые уведомления без звука</legend>
          <label className="activity-check">
            <input
              type="checkbox"
              checked={draft.game_alerts.important}
              onChange={(e) =>
                update({
                  game_alerts: {
                    ...draft.game_alerts,
                    important: e.target.checked,
                  },
                })
              }
            />{" "}
            Важные напоминания
          </label>
          {Object.entries(kinds).map(([key, label]) => (
            <label key={key} className="activity-check">
              <input
                type="checkbox"
                checked={draft.game_alerts.kinds.includes(key as Kind)}
                onChange={(e) =>
                  update({
                    game_alerts: {
                      ...draft.game_alerts,
                      kinds: e.target.checked
                        ? [...draft.game_alerts.kinds, key as Kind]
                        : draft.game_alerts.kinds.filter(
                            (kind) => kind !== key,
                          ),
                    },
                  })
                }
              />
              {label}
            </label>
          ))}
        </fieldset>
        <Button variant="ghost" onClick={onReminders}>
          Ручной игровой режим
        </Button>
      </Panel>

      <Panel title="Данные активности" className="activity-settings">
        <Button icon={Trash2} disabled={busy} onClick={() => setConfirm(true)}>
          Удалить историю активности
        </Button>
      </Panel>
      {confirm && (
        <Modal
          title="Удалить историю активности?"
          description="Будут удалены накопленные измерения активности. Задачи, таймеры и марафоны сохранятся."
          onClose={() => {
            if (!busy) setConfirm(false);
          }}
        >
          <div className="planner-actions">
            <Button disabled={busy} onClick={() => setConfirm(false)}>
              Отмена
            </Button>
            <Button
              variant="primary"
              disabled={busy}
              onClick={() =>
                void perform(async () => {
                  await clear();
                  setConfirm(false);
                  setMessage("История активности удалена");
                })
              }
            >
              Удалить историю
            </Button>
          </div>
          {error && <p role="alert">{error}</p>}
        </Modal>
      )}
    </div>
  );
}
