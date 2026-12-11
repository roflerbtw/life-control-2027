import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { Archive, FolderOpen, ShieldCheck } from "lucide-react";
import { Button, Empty, Modal, Panel } from "../components";
import {
  backup,
  basename,
  choose,
  date,
  displayPath,
  kindNames,
  preview,
  restore,
  saveBackupSettings,
  size,
  status,
} from "./model";
import type { BackupSettings as Draft, Preview, Status } from "./model";

export default function BackupSettings() {
  const [data, setData] = useState<Status>();
  const [draft, setDraft] = useState<Draft>();
  const [selected, setSelected] = useState<{ path: string; value: Preview }>();
  const [armed, setArmed] = useState(false);
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const [reload, setReload] = useState(false);
  const [historyLimit, setHistoryLimit] = useState(20);

  useEffect(() => {
    let active = true;
    void status()
      .then((value) => {
        if (active) {
          setData(value);
          setDraft(value.settings);
        }
      })
      .catch((failure) => {
        if (active) setError(String(failure));
      });
    const unlisten = listen("backups-changed", () => {
      void status()
        .then((value) => {
          if (active) setData(value);
        })
        .catch((failure) => {
          if (active) setError(String(failure));
        });
    });
    return () => {
      active = false;
      void unlisten.then((stop) => stop()).catch(() => undefined);
    };
  }, []);

  async function perform(label: string, action: () => Promise<void>) {
    setBusy(label);
    setError("");
    setMessage("");
    try {
      await action();
    } catch (failure) {
      setError(String(failure));
    } finally {
      setBusy("");
    }
  }
  async function open(path: string) {
    setArmed(false);
    setSelected({ path, value: await preview(path) });
  }
  const patch = (value: Partial<Draft>) =>
    setDraft((current) => current && { ...current, ...value });
  const refresh = async () => {
    const value = await status();
    setData(value);
    setDraft(value.settings);
  };

  if (!data || !draft)
    return (
      <Panel title="Резервные копии">
        {error ? (
          <>
            <p role="alert">{error}</p>
            <Button onClick={() => void perform("Проверяем папку…", refresh)}>
              Повторить
            </Button>
          </>
        ) : (
          <p role="status">Загружаем историю копий…</p>
        )}
      </Panel>
    );

  const previewRows = selected
    ? [
        ["Дни", selected.value.days],
        ["Задачи", selected.value.tasks],
        ["Книги", selected.value.books],
        ["Занятия", selected.value.sessions],
        ["Марафоны", selected.value.marathons],
        ["Интервалы активности", selected.value.activity_intervals],
        ["Напоминания", selected.value.personal_reminders],
      ]
    : [];
  return (
    <div className="data-stack">
      <Panel title="Резервные копии" className="data-settings">
        <div className="data-location">
          <strong>Папка копий</strong>
          <span className="muted">
            {displayPath(draft.folder ?? data.folder)}
          </span>
        </div>
        <div className="planner-actions">
          <Button
            icon={Archive}
            variant="primary"
            disabled={Boolean(busy)}
            onClick={() =>
              void perform("Создаём и проверяем копию…", async () => {
                const value = await backup();
                await refresh();
                setMessage("Копия сохранена · " + basename(value.path));
              })
            }
          >
            Создать копию
          </Button>
          <Button
            icon={FolderOpen}
            disabled={Boolean(busy)}
            onClick={() =>
              void perform("Проверяем копию…", async () => {
                const path = await choose(true);
                if (path) await open(path);
              })
            }
          >
            Открыть файл копии
          </Button>
        </div>
        {busy && <p role="status">{busy}</p>}
        {message && <p role="status">{message}</p>}
        {error && !selected && (
          <p role="alert" className="form-error">
            {error}
          </p>
        )}
        {data.last_error && (
          <p role="alert" className="form-error">
            {data.last_error}
          </p>
        )}
        {reload && (
          <Button variant="primary" onClick={() => location.reload()}>
            Открыть восстановленный профиль
          </Button>
        )}
      </Panel>

      <Panel title="Автоматическое копирование" className="data-settings">
        <form
          className="data-stack"
          onSubmit={(event) => {
            event.preventDefault();
            void perform("Сохраняем настройки…", async () => {
              await saveBackupSettings(draft);
              await refresh();
              setMessage("Настройки копирования сохранены");
            });
          }}
        >
          <label className="activity-check">
            <input
              type="checkbox"
              checked={draft.automatic}
              onChange={(event) => patch({ automatic: event.target.checked })}
            />
            Создавать копии автоматически
          </label>
          <div className="data-fields">
            <label className="data-field">
              Интервал, ч
              <input
                type="number"
                value={Number.isNaN(draft.every_hours) ? "" : draft.every_hours}
                min={1}
                max={65535}
                required
                onChange={(event) =>
                  patch({ every_hours: event.target.valueAsNumber })
                }
              />
            </label>
            <label className="data-field">
              Хранить автокопии, дней
              <input
                type="number"
                value={Number.isNaN(draft.retain_days) ? "" : draft.retain_days}
                min={0}
                max={65535}
                required
                onChange={(event) =>
                  patch({ retain_days: event.target.valueAsNumber })
                }
              />
            </label>
          </div>
          <p className="muted">
            0 дней — хранить бессрочно. Ручные и контрольные копии сохраняются
            отдельно от ротации.
          </p>
          <p className="muted">
            {data.last_success
              ? "Последняя успешная копия · " + date(data.last_success)
              : "Копий в этом расписании пока нет."}
          </p>
          <div className="planner-actions">
            <Button
              type="button"
              disabled={Boolean(busy)}
              onClick={() =>
                void perform("Выбираем папку…", async () => {
                  const folder = await choose(false);
                  if (folder) patch({ folder });
                })
              }
            >
              Выбрать папку
            </Button>
            {draft.folder && (
              <Button
                type="button"
                variant="ghost"
                disabled={Boolean(busy)}
                onClick={() => patch({ folder: null })}
              >
                Папка по умолчанию
              </Button>
            )}
            <Button variant="primary" type="submit" disabled={Boolean(busy)}>
              Сохранить настройки копирования
            </Button>
          </div>
        </form>
      </Panel>

      <Panel title="История копий" className="data-settings">
        {data.copies.length === 0 ? (
          <Empty
            compact
            icon={Archive}
            title="Копий пока нет"
            description="Создай первую копию вручную или включи автоматическое копирование."
          />
        ) : (
          <ul className="data-list">
            {data.copies.slice(0, historyLimit).map((entry) => (
              <li key={entry.path}>
                <div>
                  <strong>
                    {entry.manifest
                      ? kindNames[entry.manifest.kind]
                      : "Требуется проверка"}
                  </strong>
                  <span className="muted">
                    {date(entry.created)} · {size(entry.size)}
                    {entry.manifest &&
                      " · SQLite v" +
                        entry.manifest.schema +
                        " · Приложение " +
                        entry.manifest.app_version}
                  </span>
                  <small className="muted">{basename(entry.path)}</small>
                </div>
                <Button
                  disabled={Boolean(busy)}
                  onClick={() =>
                    void perform("Проверяем SHA-256 и SQLite…", () =>
                      open(entry.path),
                    )
                  }
                >
                  Проверить и открыть
                </Button>
              </li>
            ))}
          </ul>
        )}
        {historyLimit < data.copies.length && (
          <Button onClick={() => setHistoryLimit((current) => current + 20)}>
            Показать ещё копии
          </Button>
        )}
      </Panel>

      {selected && (
        <Modal
          wide
          title="Проверенная копия"
          description="SHA-256 совпал. SQLite и связи записей прошли проверку."
          onClose={() => {
            if (!busy) setSelected(undefined);
          }}
        >
          <div className="data-stack">
            <div className="data-location">
              <strong>
                {date(selected.value.manifest.created)} · SQLite v
                {selected.value.manifest.schema}
              </strong>
              <small className="muted">{basename(selected.path)}</small>
              <code>{selected.value.manifest.sha256}</code>
            </div>
            <dl className="data-preview">
              {previewRows.map(([name, value]) => (
                <div key={name}>
                  <dt>{name}</dt>
                  <dd>{value}</dd>
                </div>
              ))}
            </dl>
            <p className="muted">
              Восстановление заменит текущие данные. Перед заменой приложение
              сохранит отдельную проверенную копию.
            </p>
            <label className="activity-check">
              <input
                type="checkbox"
                checked={armed}
                onChange={(event) => setArmed(event.target.checked)}
              />
              Заменить текущие данные выбранной копией
            </label>
            {error && (
              <p role="alert" className="form-error">
                {error}
              </p>
            )}
            {busy && <p role="status">{busy}</p>}
            <div className="planner-actions">
              <Button
                disabled={Boolean(busy)}
                onClick={() => setSelected(undefined)}
              >
                Отмена
              </Button>
              <Button
                variant="primary"
                icon={ShieldCheck}
                disabled={!armed || Boolean(busy)}
                onClick={() =>
                  void perform(
                    "Создаём контрольную копию и восстанавливаем данные…",
                    async () => {
                      const value = await restore(
                        selected.path,
                        selected.value.manifest.sha256,
                      );
                      setSelected(undefined);
                      setReload(true);
                      setMessage(
                        "Данные восстановлены · " + basename(value.before.path),
                      );
                      if (value.warning) setError(value.warning);
                      setData(await status());
                    },
                  )
                }
              >
                Восстановить данные
              </Button>
            </div>
          </div>
        </Modal>
      )}
    </div>
  );
}
