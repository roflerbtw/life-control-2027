import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { Bell, Gamepad2, Moon, Plus, Power } from "lucide-react";
import { Button, Panel } from "../components";
import {
  checked,
  field,
  FormDialog,
  selectedDays,
  Weekdays,
} from "../planner/forms";
import { localDay, weekdays } from "../planner/model";
import {
  deletePersonal,
  kinds,
  minuteOfDay,
  savePersonal,
  showTime,
  systemSave,
  systemState,
  systemTest,
} from "./model";
import type { Kind, Personal, Settings, System } from "./model";

function EditReminder({
  item,
  close,
  refresh,
}: {
  item?: Personal;
  close: () => void;
  refresh: () => Promise<void>;
}) {
  return (
    <FormDialog
      title={item ? "Изменить напоминание" : "Новое напоминание"}
      onClose={close}
      save={async (values) => {
        const selected = selectedDays(values);
        await savePersonal({
          id: item?.id ?? null,
          title: field(values, "title"),
          date: field(values, "date"),
          minute: minuteOfDay(field(values, "time")),
          weekdays: selected.reduce((mask, day) => mask | (1 << (day - 1)), 0),
          important: checked(values, "important"),
          enabled: checked(values, "enabled"),
        });
        await refresh();
      }}
    >
      <label>
        Название
        <input
          name="title"
          autoFocus
          required
          maxLength={120}
          defaultValue={item?.title}
        />
      </label>
      <div className="form-grid">
        <label>
          Начальная дата
          <input
            type="date"
            name="date"
            required
            defaultValue={item?.date ?? localDay(new Date())}
          />
        </label>
        <label>
          Время
          <input
            type="time"
            name="time"
            required
            defaultValue={showTime(item?.minute ?? 18 * 60)}
          />
        </label>
      </div>
      <Weekdays
        initial={weekdays.flatMap((_, i) =>
          (item?.weekdays ?? 0) & (1 << i) ? [i + 1] : [],
        )}
        legend="Повторять по дням недели"
      />
      <p className="muted">
        Если дни недели не выбраны, напоминание сработает один раз.
      </p>
      <label className="planner-check">
        <input
          type="checkbox"
          name="important"
          defaultChecked={item?.important}
        />{" "}
        Важное
      </label>
      <label className="planner-check">
        <input
          type="checkbox"
          name="enabled"
          defaultChecked={item?.enabled ?? true}
        />{" "}
        Активно
      </label>
    </FormDialog>
  );
}

export default function SystemSettings() {
  const [state, setState] = useState<System>();
  const [draft, setDraft] = useState<Settings>();
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);
  const [dialog, setDialog] = useState<{
    kind: "edit" | "delete";
    item?: Personal;
  }>();
  const [dirty, setDirty] = useState(false);

  async function refresh() {
    const snapshot = await systemState();
    setState(snapshot);
    setDraft((current) => current ?? snapshot.settings);
  }
  useEffect(() => {
    let active = true;
    void systemState()
      .then((value) => {
        if (active) {
          setState(value);
          setDraft(value.settings);
        }
      })
      .catch((cause) => {
        if (active) setError(String(cause));
      });
    return () => {
      active = false;
    };
  }, []);
  useEffect(() => {
    let active = true;
    const settings = listen<Settings>("system-settings", (event) => {
      if (active) {
        setState((value) => value && { ...value, settings: event.payload });
        if (!dirty) setDraft(event.payload);
      }
    });
    const failures = listen<string>("system-error", (event) => {
      if (active) setError(event.payload);
    });
    return () => {
      active = false;
      void settings.then((off) => off()).catch(() => {});
      void failures.then((off) => off()).catch(() => {});
    };
  }, [dirty]);

  function update<K extends keyof Settings>(key: K, value: Settings[K]) {
    setDraft((previous) => previous && { ...previous, [key]: value });
    setDirty(true);
    setMessage("");
  }

  if (!state || !draft)
    return (
      <p role={error ? "alert" : "status"}>
        {error || "Загружаем настройки Windows…"}
      </p>
    );
  const save = async () => {
    setBusy(true);
    setError("");
    try {
      await systemSave(draft);
      await refresh();
      setDirty(false);
      setMessage("Настройки сохранены");
    } catch (cause) {
      setError(String(cause));
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="system-settings">
      {(error || state.last_error) && (
        <p className="error-inline" role="alert">
          {error || state.last_error}
        </p>
      )}
      <form
        className="planner-form system-form"
        onSubmit={(event) => {
          event.preventDefault();
          void save();
        }}
      >
        <Panel title="Уведомления Windows">
          <div className="system-fields">
            <label className="planner-check">
              <input
                type="checkbox"
                checked={draft.notifications}
                onChange={(e) => update("notifications", e.target.checked)}
              />{" "}
              Системные уведомления
            </label>
            <label className="planner-check">
              <input
                type="checkbox"
                checked={draft.sound}
                onChange={(e) => update("sound", e.target.checked)}
              />{" "}
              Воспроизводить звук
            </label>
            <div className="form-grid">
              {(Object.entries(kinds) as [Kind, string][]).map(
                ([id, title]) => (
                  <label key={id} className="planner-check">
                    <input
                      type="checkbox"
                      checked={draft.kinds.includes(id)}
                      onChange={(e) =>
                        update(
                          "kinds",
                          e.target.checked
                            ? [...draft.kinds, id]
                            : draft.kinds.filter((value) => value !== id),
                        )
                      }
                    />
                    {title}
                  </label>
                ),
              )}
            </div>
            <div className="form-grid">
              <label>
                Напомнить заранее, мин
                <input
                  type="number"
                  min={0}
                  max={1440}
                  required
                  value={
                    Number.isNaN(draft.lead_minutes) ? "" : draft.lead_minutes
                  }
                  onChange={(e) =>
                    update("lead_minutes", e.target.valueAsNumber)
                  }
                />
              </label>
              <label>
                Повтор обязательных, мин
                <input
                  type="number"
                  min={0}
                  max={1440}
                  required
                  value={
                    Number.isNaN(draft.repeat_minutes)
                      ? ""
                      : draft.repeat_minutes
                  }
                  onChange={(e) =>
                    update("repeat_minutes", e.target.valueAsNumber)
                  }
                />
              </label>
              <label>
                Отложить на, мин
                <input
                  type="number"
                  min={1}
                  max={1440}
                  required
                  value={
                    Number.isNaN(draft.snooze_minutes)
                      ? ""
                      : draft.snooze_minutes
                  }
                  onChange={(e) =>
                    update("snooze_minutes", e.target.valueAsNumber)
                  }
                />
              </label>
              <label>
                Напомнить о целях в
                <input
                  type="time"
                  required
                  value={showTime(draft.goals_at)}
                  onChange={(e) =>
                    e.target.value &&
                    update("goals_at", minuteOfDay(e.target.value))
                  }
                />
              </label>
              <label>
                Напомнить об итоге дня в
                <input
                  type="time"
                  required
                  value={showTime(draft.end_day_at)}
                  onChange={(e) =>
                    e.target.value &&
                    update("end_day_at", minuteOfDay(e.target.value))
                  }
                />
              </label>
            </div>
            <p className="muted">
              Ноль отключает повтор. Напоминания работают, пока LIFE CONTROL
              открыт или свёрнут в трей.
            </p>
            <div>
              <Button
                type="button"
                icon={Bell}
                disabled={!state.settings.notifications || busy}
                onClick={() =>
                  void systemTest()
                    .then(() =>
                      setMessage("Пробное напоминание поставлено в очередь"),
                    )
                    .catch((cause) => setError(String(cause)))
                }
              >
                Пробное уведомление
              </Button>
            </div>
          </div>
        </Panel>
        <Panel title="Тишина и игровой режим">
          <div className="system-fields">
            <label className="planner-check">
              <input
                type="checkbox"
                checked={draft.quiet}
                onChange={(e) => update("quiet", e.target.checked)}
              />
              <Moon size={16} /> Тихий режим
            </label>
            <label className="planner-check">
              <input
                type="checkbox"
                checked={draft.game}
                onChange={(e) => update("game", e.target.checked)}
              />
              <Gamepad2 size={16} /> Игровой режим
            </label>
            <label className="planner-check">
              <input
                type="checkbox"
                checked={Boolean(draft.quiet_hours)}
                onChange={(e) =>
                  update(
                    "quiet_hours",
                    e.target.checked ? [22 * 60, 8 * 60] : null,
                  )
                }
              />{" "}
              Расписание тишины
            </label>
            {draft.quiet_hours && (
              <div className="form-grid">
                <label>
                  С
                  <input
                    type="time"
                    required
                    value={showTime(draft.quiet_hours[0])}
                    onChange={(e) =>
                      e.target.value &&
                      draft.quiet_hours &&
                      update("quiet_hours", [
                        minuteOfDay(e.target.value),
                        draft.quiet_hours[1],
                      ])
                    }
                  />
                </label>
                <label>
                  До
                  <input
                    type="time"
                    required
                    value={showTime(draft.quiet_hours[1])}
                    onChange={(e) =>
                      e.target.value &&
                      draft.quiet_hours &&
                      update("quiet_hours", [
                        draft.quiet_hours[0],
                        minuteOfDay(e.target.value),
                      ])
                    }
                  />
                </label>
              </div>
            )}
            <label className="planner-check">
              <input
                type="checkbox"
                checked={draft.allow_important}
                onChange={(e) => update("allow_important", e.target.checked)}
              />{" "}
              Показывать важные напоминания без звука
            </label>
          </div>
        </Panel>
        <Panel title="Закрытие и автозапуск">
          <div className="system-fields">
            <label>
              При закрытии окна
              <select
                value={draft.close_behavior}
                onChange={(e) =>
                  update(
                    "close_behavior",
                    e.target.value as Settings["close_behavior"],
                  )
                }
              >
                <option value="ask">Спросить</option>
                <option value="tray">Свернуть в трей</option>
                <option value="exit">Завершить приложение</option>
              </select>
            </label>
            <label className="planner-check">
              <input
                type="checkbox"
                checked={draft.autostart}
                onChange={(e) => update("autostart", e.target.checked)}
              />
              <Power size={16} /> Запускать вместе с Windows
            </label>
            {draft.autostart && (
              <label>
                Как запускать
                <select
                  value={draft.autostart_tray ? "tray" : "window"}
                  onChange={(e) =>
                    update("autostart_tray", e.target.value === "tray")
                  }
                >
                  <option value="tray">В системном трее</option>
                  <option value="window">С открытым окном</option>
                </select>
              </label>
            )}
            {state.settings.autostart !== state.autostart_registered && (
              <p className="muted">
                Запись автозапуска Windows отличается от сохранённой настройки.
                Сохрани выбор, чтобы обновить её.
              </p>
            )}
          </div>
        </Panel>
        <div className="system-save">
          <Button
            type="submit"
            variant="primary"
            disabled={
              busy ||
              (!dirty &&
                state.settings.autostart === state.autostart_registered)
            }
          >
            Сохранить настройки
          </Button>
          {message && <span role="status">{message}</span>}
        </div>
      </form>
      <Panel
        title="Личные напоминания"
        action={
          <Button icon={Plus} onClick={() => setDialog({ kind: "edit" })}>
            Добавить
          </Button>
        }
      >
        {state.personal.length ? (
          <ul className="study-log">
            {state.personal.map((item) => (
              <li key={item.id}>
                <div>
                  <strong>{item.title}</strong>
                  <p className="muted">
                    {item.date} · {showTime(item.minute)}
                    {item.weekdays
                      ? " · " +
                        weekdays
                          .filter((_, i) => item.weekdays & (1 << i))
                          .join(", ")
                      : ""}
                    {item.important && " · важное"}
                    {!item.enabled && " · выключено"}
                  </p>
                </div>
                <div className="study-actions">
                  <Button onClick={() => setDialog({ kind: "edit", item })}>
                    Изменить
                  </Button>
                  <Button
                    variant="ghost"
                    onClick={() => setDialog({ kind: "delete", item })}
                  >
                    Удалить
                  </Button>
                </div>
              </li>
            ))}
          </ul>
        ) : (
          <p className="muted">Личных напоминаний пока нет.</p>
        )}
      </Panel>
      {dialog?.kind === "edit" && (
        <EditReminder
          item={dialog.item}
          close={() => setDialog(undefined)}
          refresh={refresh}
        />
      )}
      {dialog?.kind === "delete" && dialog.item?.id && (
        <FormDialog
          title="Удалить напоминание"
          onClose={() => setDialog(undefined)}
          submit="Удалить"
          save={async () => {
            if (dialog.item?.id) await deletePersonal(dialog.item.id);
            await refresh();
          }}
        >
          <p>{dialog.item.title}</p>
        </FormDialog>
      )}
    </div>
  );
}
