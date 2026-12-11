import { useMemo, useState } from "react";
import { BadgeInfo, ScrollText } from "lucide-react";
import { Button, Panel } from "../components";
import license from "../../LICENSE?raw";

const changes = [
  [
    "P9.1",
    "Локальная справка, интерактивный тур, предпросмотр диагностического отчёта и история изменений.",
  ],
  [
    "P9",
    "Проверяемые копии SQLite, восстановление, экспорт, выбранное удаление и поиск по настройкам.",
  ],
  [
    "P7–P8",
    "Напоминания Windows, трей, добровольный автозапуск, локальная активность и автоматический игровой режим.",
  ],
  [
    "P5–P6",
    "Статистика, перекрывающиеся марафоны, библиотека и таймеры обучения и чтения.",
  ],
  [
    "P3–P4",
    "Недельный конструктор, задачи, привычки, завершение дня, история и журнал исправлений.",
  ],
  [
    "P1–P2",
    "Общая SQLite, обе темы, адаптивная оболочка и AUTO / PREMIUM / LITE.",
  ],
] as const;

const packageList = () => import("../../docs/DEPENDENCY-LICENSES.md?raw");

export default function About({
  version,
  sqlite,
}: {
  version: string;
  sqlite: string;
}) {
  const [inventory, setInventory] = useState<string>();
  const [query, setQuery] = useState("");
  const [limit, setLimit] = useState(24);
  const [inventoryError, setInventoryError] = useState(false);
  const dependencies = useMemo(() => {
    let ecosystem = "Rust";
    return (inventory ?? "").split("\n").flatMap((line) => {
      if (line.startsWith("## npm")) ecosystem = "npm";
      if (!line.startsWith("| ") || line.startsWith("| Package")) return [];
      const [, name, version, license] = line
        .split("|")
        .map((part) => part.trim());
      return name && version && license
        ? [{ name, version, license, ecosystem }]
        : [];
    });
  }, [inventory]);
  const matching = dependencies.filter((item) =>
    `${item.name} ${item.license} ${item.ecosystem}`
      .toLowerCase()
      .includes(query.trim().toLowerCase()),
  );

  return (
    <div className="support-stack">
      <Panel title="LIFE CONTROL 2027" className="support-panel about-intro">
        <BadgeInfo size={24} className="support-accent" aria-hidden="true" />
        <dl className="support-metadata">
          <div>
            <dt>Версия приложения</dt>
            <dd>{version}</dd>
          </div>
          <div>
            <dt>Разработчик</dt>
            <dd>LIFE CONTROL contributors</dd>
          </div>
          <div>
            <dt>Лицензия проекта</dt>
            <dd>MIT</dd>
          </div>
          <div>
            <dt>Технологии</dt>
            <dd>Tauri 2, React, TypeScript, Rust, SQLite {sqlite}, WebView2</dd>
          </div>
        </dl>
        <details className="support-disclosure">
          <summary>Текст лицензии MIT</summary>
          <pre className="support-pre">{license}</pre>
        </details>
      </Panel>
      <Panel title="Что нового" className="support-panel support-stack">
        <p>{changes[0][1]}</p>
        <details className="support-disclosure">
          <summary>История изменений</summary>
          <ol className="change-list">
            {changes.map(([stage, summary]) => (
              <li key={stage}>
                <strong>{stage}</strong>
                <p>{summary}</p>
              </li>
            ))}
          </ol>
        </details>
      </Panel>
      <Panel
        title="Лицензии зависимостей"
        className="support-panel support-stack"
      >
        <p className="muted">
          Объявленные лицензии библиотек Windows и ресурсов интерфейса.
        </p>
        {!inventory ? (
          <Button
            icon={ScrollText}
            onClick={() => {
              setInventoryError(false);
              void packageList()
                .then((result) => setInventory(result.default))
                .catch(() => setInventoryError(true));
            }}
          >
            Показать лицензии зависимостей
          </Button>
        ) : (
          <div className="support-stack">
            <label className="support-field">
              Поиск по названию или лицензии
              <input
                type="search"
                value={query}
                onChange={(event) => {
                  setQuery(event.target.value);
                  setLimit(24);
                }}
              />
            </label>
            <p className="muted" role="status">
              Пакетов найдено: {matching.length}
            </p>
            <ul className="dependency-list">
              {matching.slice(0, limit).map((item) => (
                <li key={`${item.ecosystem}/${item.name}/${item.version}`}>
                  <strong>{item.name}</strong>
                  <span>
                    {item.version} · {item.ecosystem}
                  </span>
                  <span>{item.license}</span>
                </li>
              ))}
            </ul>
            {matching.length > limit && (
              <Button onClick={() => setLimit((value) => value + 24)}>
                Показать ещё
              </Button>
            )}
          </div>
        )}
        {inventoryError && (
          <p role="alert" className="form-error">
            Не удалось открыть список. Повторите попытку.
          </p>
        )}
      </Panel>
    </div>
  );
}
