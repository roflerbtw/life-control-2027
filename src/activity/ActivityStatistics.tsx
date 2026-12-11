import { useCallback, useEffect, useState } from "react";
import { Activity, RotateCw, SlidersHorizontal } from "lucide-react";
import { Button, Empty, PageHeader, Panel } from "../components";
import { localDay } from "../planner/model";
import { duration, report } from "./model";
import type { ActivityReport, Segment, Totals } from "./model";

const metrics: { key: keyof Totals; label: string }[] = [
  { key: "active_ms", label: "Активное время" },
  { key: "idle_ms", label: "Бездействие" },
  { key: "work_ms", label: "Рабочее время" },
  { key: "game_ms", label: "Игровое время" },
];

function firstDay(today: string) {
  const date = new Date(today + "T12:00:00");
  date.setDate(date.getDate() - 6);
  return localDay(date);
}

function timestamp(ms: number, zone: string) {
  return new Intl.DateTimeFormat("ru-RU", {
    timeZone: zone,
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  }).format(ms);
}

export default function ActivityStatistics({
  today,
  zone,
  onSettings,
}: {
  today: string;
  zone: string;
  onSettings: () => void;
}) {
  const [range, setRange] = useState(() => ({
    from: firstDay(today),
    to: today,
  }));
  const [result, setResult] = useState<ActivityReport>();
  const [entries, setEntries] = useState<Segment[]>([]);
  const [next, setNext] = useState<number | null>(null);
  const [enabled, setEnabled] = useState<boolean>();
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(false);
  const load = useCallback(
    async (signal?: AbortSignal) => {
      setLoading(true);
      setError("");
      try {
        const data = await report(zone, range.from, range.to);
        if (signal?.aborted) return;
        setResult(data);
        setEnabled(data.enabled);
        setEntries(data.segments);
        setNext(data.next_before);
      } catch (cause) {
        if (!signal?.aborted) setError(String(cause));
      } finally {
        if (!signal?.aborted) setLoading(false);
      }
    },
    [range, zone],
  );

  useEffect(() => {
    const request = new AbortController();
    void load(request.signal);
    return () => request.abort();
  }, [load]);

  const peak = Math.max(
    1,
    ...(result?.days.map((day) => day.active_ms + day.idle_ms) ?? []),
  );
  const hasData = Boolean(
    result &&
    (result.current.active_ms ||
      result.current.idle_ms ||
      result.previous.active_ms ||
      result.previous.idle_ms),
  );

  async function older() {
    if (next === null || loading) return;
    setLoading(true);
    setError("");
    try {
      const page = await report(zone, range.from, range.to, next);
      setEntries((rows) => [...rows, ...page.segments]);
      setNext(page.next_before);
    } catch (cause) {
      setError(String(cause));
    } finally {
      setLoading(false);
    }
  }

  return (
    <div className="activity-stack">
      <PageHeader
        eyebrow="ВАШИ РЕЗУЛЬТАТЫ"
        title="Активность за компьютером"
        description="Измерения Windows. Таймеры, задания и марафоны учитываются отдельно."
        action={
          <Button icon={SlidersHorizontal} onClick={onSettings}>
            Настроить мониторинг
          </Button>
        }
      />
      <Panel className="activity-settings">
        <form
          className="activity-fields"
          onSubmit={(event) => {
            event.preventDefault();
            const value = new FormData(event.currentTarget);
            setResult(undefined);
            setRange({
              from: String(value.get("from")),
              to: String(value.get("to")),
            });
          }}
        >
          <label className="activity-field">
            С
            <input
              type="date"
              name="from"
              required
              max={today}
              defaultValue={range.from}
            />
          </label>
          <label className="activity-field">
            По
            <input
              type="date"
              name="to"
              required
              max={today}
              defaultValue={range.to}
            />
          </label>
          <Button type="submit" disabled={loading}>
            Показать период
          </Button>
          <Button
            type="button"
            className="activity-refresh"
            icon={RotateCw}
            disabled={loading}
            onClick={() => void load()}
          >
            Обновить
          </Button>
        </form>
        {enabled !== undefined && (
          <p className="activity-state" data-recording={enabled}>
            {enabled
              ? "Мониторинг включён · есть задержка записи до минуты"
              : "Мониторинг выключен"}
          </p>
        )}
        {error && (
          <p role="alert" className="form-error">
            {error}
          </p>
        )}
        {loading && <p role="status">Загружаем интервалы…</p>}
      </Panel>
      {result && !hasData && (
        <Panel>
          <Empty
            icon={Activity}
            title="За этот период данных нет"
            description={
              enabled
                ? "Измени период или подожди, пока накопятся измерения."
                : "Включи мониторинг, чтобы начать собирать измерения."
            }
            action={
              !enabled && (
                <Button onClick={onSettings}>Открыть настройки</Button>
              )
            }
          />
        </Panel>
      )}
      {result && hasData && (
        <>
          <Panel title="Сравнение с предыдущим периодом">
            <p className="muted">
              {result.previous_from} — {result.previous_to}
            </p>
            <dl className="activity-metrics">
              {metrics.map(({ key, label }) => (
                <div key={key}>
                  <dt>{label}</dt>
                  <dd>{duration(result.current[key])}</dd>
                  <small>Ранее {duration(result.previous[key])}</small>
                </div>
              ))}
            </dl>
          </Panel>
          <Panel title="Динамика активности">
            <div className="activity-legend">
              <span>Активное время</span>
              <span>Бездействие</span>
            </div>
            <ol className="activity-chart">
              {result.days.map((day) => (
                <li key={day.date}>
                  <time dateTime={day.date}>
                    {day.date.slice(8)}.{day.date.slice(5, 7)}
                    {day.through !== day.date && (
                      <small>
                        {day.through.slice(8)}.{day.through.slice(5, 7)}
                      </small>
                    )}
                  </time>
                  <div className="activity-bar" aria-hidden="true">
                    <i style={{ width: (day.active_ms / peak) * 100 + "%" }} />
                    <i style={{ width: (day.idle_ms / peak) * 100 + "%" }} />
                  </div>
                  <span>
                    {duration(day.active_ms)} / {duration(day.idle_ms)}
                  </span>
                </li>
              ))}
            </ol>
          </Panel>
          <div className="activity-breakdown">
            <Panel title="Время по приложениям">
              {result.apps.length === 0 ? (
                <p className="muted">
                  У выбранных приложений пока нет времени.
                </p>
              ) : (
                <ul className="activity-totals">
                  {result.apps.map(({ name, ms }) => (
                    <li key={name}>
                      <span>{name}</span>
                      <strong>{duration(ms)}</strong>
                    </li>
                  ))}
                </ul>
              )}
            </Panel>
            <Panel title="Время по категориям">
              {result.categories.length === 0 ? (
                <p className="muted">Для категорий пока нет измерений.</p>
              ) : (
                <ul className="activity-totals">
                  {result.categories.map(({ name, ms, schedule_category }) => (
                    <li key={name}>
                      <span>
                        {name}
                        {schedule_category && (
                          <small>Расписание · {schedule_category}</small>
                        )}
                      </span>
                      <strong>{duration(ms)}</strong>
                    </li>
                  ))}
                </ul>
              )}
            </Panel>
          </div>
          <Panel title="История активности">
            {entries.length === 0 ? (
              <p className="muted">В выбранном периоде интервалов нет.</p>
            ) : (
              <ol className="activity-history">
                {entries.map((item) => (
                  <li key={item.start_ms}>
                    <div>
                      <strong>
                        {item.state === "idle"
                          ? "Бездействие"
                          : (item.executable ?? "Активность без категории")}
                      </strong>
                      {item.category && <small>{item.category}</small>}
                    </div>
                    <time dateTime={new Date(item.start_ms).toISOString()}>
                      {timestamp(item.start_ms, zone)}
                    </time>
                    <span>{duration(item.end_ms - item.start_ms)}</span>
                  </li>
                ))}
              </ol>
            )}
            {next !== null && (
              <Button disabled={loading} onClick={() => void older()}>
                Показать более ранние интервалы
              </Button>
            )}
          </Panel>
        </>
      )}
    </div>
  );
}
