import { useEffect, useState } from "react";
import { Download, FolderOpen, Trash2, Upload } from "lucide-react";
import { Button, Modal, Panel } from "../components";
import { localDay } from "../planner/model";
import {
  basename,
  choose,
  displayPath,
  exportTo,
  remove,
  reset,
  size,
  status,
} from "./model";
import type { Export, Removal, Status } from "./model";

const available = {
  activity: "История активности",
  reminders: "Личные напоминания",
  covers: "Изображения обложек книг",
} as const;

export default function DataSettings({ onImport }: { onImport: () => void }) {
  const [data, setData] = useState<Status>();
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const [dialog, setDialog] = useState<"delete" | "reset">();
  const [items, setItems] = useState<Removal[]>([]);
  const [phrase, setPhrase] = useState("");
  const [reload, setReload] = useState(false);
  const [from, setFrom] = useState(() => {
    const now = new Date();
    now.setDate(now.getDate() - 6);
    return localDay(now);
  });
  const [to, setTo] = useState(() => localDay(new Date()));
  const [format, setFormat] = useState<"statistics_json" | "statistics_csv">(
    "statistics_csv",
  );

  useEffect(() => {
    let active = true;
    void status()
      .then((value) => {
        if (active) setData(value);
      })
      .catch((failure) => {
        if (active) setError(String(failure));
      });
    return () => {
      active = false;
    };
  }, []);

  async function perform(label: string, action: () => Promise<void>) {
    setBusy(label);
    setMessage("");
    setError("");
    try {
      await action();
    } catch (failure) {
      setError(String(failure));
    } finally {
      setBusy("");
    }
  }
  function write(kind: Export) {
    void perform("Готовим локальный файл…", async () => {
      const folder = await choose(false);
      if (folder) {
        const path = await exportTo(folder, kind);
        setMessage("Файл сохранён · " + displayPath(path));
      }
    });
  }

  return (
    <div className="data-stack">
      <Panel title="Локальные данные" className="data-settings">
        {data ? (
          <dl className="data-details">
            <div>
              <dt>Файл SQLite</dt>
              <dd>{displayPath(data.database)}</dd>
            </div>
            <div>
              <dt>Размер базы</dt>
              <dd>{size(data.database_bytes)}</dd>
            </div>
            <div>
              <dt>Текущий журнал SQLite</dt>
              <dd>{size(data.journal_bytes)}</dd>
            </div>
          </dl>
        ) : (
          <p className="muted">
            {error
              ? "Не удалось прочитать сведения о базе."
              : "Загружаем сведения о базе…"}
          </p>
        )}
        {busy && <p role="status">{busy}</p>}
        {message && (
          <p role="status" className="data-location">
            {message}
          </p>
        )}
        {error && !dialog && (
          <p role="alert" className="form-error">
            {error}
          </p>
        )}
        {reload && (
          <Button variant="primary" onClick={() => location.reload()}>
            Открыть новый профиль
          </Button>
        )}
      </Panel>

      <Panel title="Экспорт" className="data-settings">
        <div className="data-action-row">
          <div>
            <strong>Личные данные</strong>
            <p className="muted">
              JSON со всеми таблицами, настройками и записями текущего профиля.
            </p>
          </div>
          <Button
            icon={Download}
            disabled={Boolean(busy) || reload}
            onClick={() => write({ kind: "personal" })}
          >
            Экспортировать личные данные
          </Button>
        </div>
        <div className="data-action-row">
          <div>
            <strong>Шаблоны расписания</strong>
            <p className="muted">
              Шаблоны для переноса в конструктор в отдельном JSON.
            </p>
          </div>
          <div className="planner-actions">
            <Button icon={Upload} onClick={onImport} disabled={reload}>
              Импортировать
            </Button>
            <Button
              icon={Download}
              disabled={Boolean(busy) || reload}
              onClick={() => write({ kind: "templates" })}
            >
              Экспортировать шаблоны
            </Button>
          </div>
        </div>
        <form
          className="data-stack"
          onSubmit={(event) => {
            event.preventDefault();
            write({ kind: format, from, to });
          }}
        >
          <strong>Статистика</strong>
          <p className="muted">
            Дисциплина, занятия и измерения Windows за выбранный период.
          </p>
          <div className="data-fields">
            <label className="data-field">
              С
              <input
                type="date"
                required
                value={from}
                max={to}
                onChange={(event) => setFrom(event.target.value)}
              />
            </label>
            <label className="data-field">
              По
              <input
                type="date"
                required
                value={to}
                min={from}
                max={localDay(new Date())}
                onChange={(event) => setTo(event.target.value)}
              />
            </label>
            <label className="data-field">
              Формат
              <select
                value={format}
                onChange={(event) =>
                  setFormat(event.target.value as typeof format)
                }
              >
                <option value="statistics_csv">CSV</option>
                <option value="statistics_json">JSON</option>
              </select>
            </label>
            <Button
              type="submit"
              icon={FolderOpen}
              disabled={Boolean(busy) || reload}
            >
              Экспортировать статистику
            </Button>
          </div>
        </form>
      </Panel>

      <Panel title="Управление данными" className="data-settings">
        <fieldset className="data-removal">
          <legend>Что удалить</legend>
          {Object.entries(available).map(([key, label]) => (
            <label key={key} className="activity-check">
              <input
                type="checkbox"
                checked={items.includes(key as Removal)}
                onChange={(event) =>
                  setItems((current) =>
                    event.target.checked
                      ? [...current, key as Removal]
                      : current.filter((item) => item !== key),
                  )
                }
              />
              {label}
            </label>
          ))}
        </fieldset>
        <div className="planner-actions">
          <Button
            icon={Trash2}
            disabled={!items.length || Boolean(busy) || reload}
            onClick={() => {
              setError("");
              setDialog("delete");
            }}
          >
            Удалить выбранное
          </Button>
          <Button
            variant="ghost"
            disabled={Boolean(busy) || reload}
            onClick={() => {
              setPhrase("");
              setError("");
              setDialog("reset");
            }}
          >
            Полный сброс приложения
          </Button>
        </div>
      </Panel>

      {dialog && (
        <Modal
          title={
            dialog === "reset"
              ? "Полный сброс приложения"
              : "Удалить выбранные данные?"
          }
          description={
            dialog === "reset"
              ? "Текущие записи и настройки будут заменены чистым профилем. Перед сбросом сохранится проверенная копия."
              : items.map((item) => available[item]).join(", ")
          }
          onClose={() => {
            if (!busy) setDialog(undefined);
          }}
        >
          <div className="data-stack">
            {dialog === "reset" && (
              <label className="data-field">
                Введи СБРОС
                <input
                  autoComplete="off"
                  value={phrase}
                  onChange={(event) => setPhrase(event.target.value)}
                />
              </label>
            )}
            {busy && <p role="status">{busy}</p>}
            {error && (
              <p role="alert" className="form-error">
                {error}
              </p>
            )}
            <div className="planner-actions">
              <Button
                disabled={Boolean(busy)}
                onClick={() => setDialog(undefined)}
              >
                Отмена
              </Button>
              {dialog === "delete" ? (
                <Button
                  icon={Trash2}
                  variant="primary"
                  disabled={Boolean(busy)}
                  onClick={() =>
                    void perform("Удаляем выбранное…", async () => {
                      await remove(items);
                      setDialog(undefined);
                      setItems([]);
                      setMessage("Выбранные данные удалены");
                    })
                  }
                >
                  Подтвердить удаление
                </Button>
              ) : (
                <Button
                  variant="primary"
                  disabled={phrase.trim() !== "СБРОС" || Boolean(busy)}
                  onClick={() =>
                    void perform(
                      "Сохраняем контрольную копию и сбрасываем профиль…",
                      async () => {
                        const value = await reset(phrase);
                        setDialog(undefined);
                        setReload(true);
                        setMessage(
                          "Профиль сброшен · " + basename(value.before.path),
                        );
                        if (value.warning) setError(value.warning);
                      },
                    )
                  }
                >
                  Сбросить приложение
                </Button>
              )}
            </div>
          </div>
        </Modal>
      )}
    </div>
  );
}
