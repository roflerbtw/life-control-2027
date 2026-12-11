import { lazy, Suspense, useEffect, useState } from "react";
import { Award, CalendarDays } from "lucide-react";
import { Button, PageHeader, Panel } from "../components";
import { percent, duration } from "../history/model";
import { kindNames } from "../planner/model";
import { counted } from "../study/model";
import { Heatmap, Ring, Trend } from "./charts";
import {
  achievements,
  formatDay,
  formatNumber,
  formatRange,
  habitTrend,
  report,
} from "./model";
import type { Achievement, Bucket, Period, Report, Totals } from "./model";

const periods = {
  today: "Сегодня",
  week: "Неделя",
  month: "Месяц",
  year: "Год",
  all: "Всё время",
  custom: "Диапазон",
} as const;
const habits = kindNames as Record<string, string>;
const habitId = (row: Report["habits"][number]) => row.kind + ":" + row.key;

const ActivityStatistics = lazy(() => import("../activity/ActivityStatistics"));

export default function Statistics({ today, zone, onActivitySettings }: {today:string; zone:string; onActivitySettings:()=>void}) {
  const [active,setActive]=useState(false);
  return <>
    <div className="activity-switch" aria-label="Вид статистики">
      <Button variant={active ? "secondary" : "primary"} aria-pressed={!active} onClick={() => setActive(false)}>Дисциплина</Button>
      <Button variant={active ? "primary" : "secondary"} aria-pressed={active} onClick={() => setActive(true)}>Активность</Button>
    </div>
    {active ? <Suspense fallback={<p role="status">Загружаем активность…</p>}>
      <ActivityStatistics today={today} zone={zone} onSettings={onActivitySettings} />
    </Suspense> : <DisciplineStatistics today={today} zone={zone} />}
  </>;
}

function DisciplineStatistics({today,zone}: {today:string;zone:string}) {
  const [period, setPeriod] = useState<Period>({ kind: "week" });
  const [custom, setCustom] = useState(false);
  const [data, setData] = useState<Report>();
  const [error, setError] = useState("");
  const [badges, setBadges] = useState<Achievement[]>();
  const [badgeError, setBadgeError] = useState("");
  const [badgeLoading, setBadgeLoading] = useState(false);
  const [pickedHabit, setPickedHabit] = useState("");
  const [habitData, setHabitData] = useState<{
    report: Report;
    id: string;
    buckets: Bucket[];
  }>();
  const [habitError, setHabitError] = useState("");
  const picked = data?.habits.find((row) => habitId(row) === pickedHabit);
  useEffect(() => {
    if (!data || !picked) return;
    let active = true;
    void habitTrend(data.range, picked)
      .then((buckets) => {
        if (active) {
          setHabitData({ report: data, id: habitId(picked), buckets });
          setHabitError("");
        }
      })
      .catch((error) => {
        if (active) setHabitError(String(error));
      });
    return () => {
      active = false;
    };
  }, [data, picked]);
  useEffect(() => {
    let active = true;
    void report(period, zone)
      .then((value) => {
        if (active) {
          setData(value);
          setError("");
        }
      })
      .catch((cause) => {
        if (active) setError(String(cause));
      });
    return () => {
      active = false;
    };
  }, [period, today, zone]);
  function choose(kind: Exclude<Period["kind"], "custom">) {
    setCustom(false);
    setData(undefined);
    setError("");
    setPeriod({ kind });
  }
  async function loadBadges() {
    setBadgeLoading(true);
    try {
      setBadges(await achievements());
      setBadgeError("");
    } catch (e) {
      setBadgeError(String(e));
    } finally {
      setBadgeLoading(false);
    }
  }
  const totals = data?.totals;
  const allFinished = totals ? totals.done + totals.late : 0;
  const possible =
    allFinished + (totals?.missed ?? 0) + (totals?.unfinished ?? 0);
  const timeTotal =
    data?.categories.reduce(
      (total, category) => total + (category.actual ?? 0),
      0,
    ) ?? 0;
  return (
    <>
      <PageHeader
        eyebrow="ВАШИ РЕЗУЛЬТАТЫ"
        title="Статистика"
        description={
          data
            ? formatRange(data.range)
            : "Выбери период, чтобы увидеть результаты."
        }
      />
      <Panel className="analytics-period">
        <div className="planner-actions" aria-label="Период статистики">
          {Object.entries(periods).map(([key, label]) => (
            <Button
              key={key}
              variant={
                (custom ? key === "custom" : period.kind === key)
                  ? "primary"
                  : "secondary"
              }
              aria-pressed={custom ? key === "custom" : period.kind === key}
              onClick={() =>
                key === "custom"
                  ? setCustom(true)
                  : choose(key as Exclude<Period["kind"], "custom">)
              }
            >
              {label}
            </Button>
          ))}
        </div>
        {custom && (
          <form
            className="analytics-dates"
            onSubmit={(event) => {
              event.preventDefault();
              const values = new FormData(event.currentTarget);
              setData(undefined);
              setError("");
              setPeriod({
                kind: "custom",
                from: String(values.get("from")),
                to: String(values.get("to")),
              });
            }}
          >
            <label>
              Начало
              <input
                type="date"
                name="from"
                required
                max={today}
                defaultValue={data?.range.from ?? today}
              />
            </label>
            <label>
              Окончание
              <input
                type="date"
                name="to"
                required
                max={today}
                defaultValue={data?.range.to ?? today}
              />
            </label>
            <Button type="submit" icon={CalendarDays}>
              Применить
            </Button>
          </form>
        )}
      </Panel>
      {error && (
        <p className="error-inline" role="alert">
          {error}
        </p>
      )}
      {!data && !error && <p role="status">Загружаем статистику…</p>}
      {data && totals && (
        <div className="analytics-dashboard" data-testid="analytics-report">
          <Panel title="Дисциплина по дням" className="analytics-wide">
            <div className="analytics-main-grid">
              <div className="analytics-score">
                <p className="muted">Средняя итоговая дисциплина</p>
                <strong
                  className="analytics-number"
                  data-testid="analytics-average"
                >
                  {percent(totals.average)}
                </strong>
                <p>
                  {totals.closed} завершено · {totals.scored} с итоговым
                  процентом
                </p>
                <p>
                  {totals.successful} успешных из {totals.with_target} с
                  известным порогом
                </p>
              </div>
              <Trend points={data.trend} kind="score" />
            </div>
            <dl className="analytics-kpis">
              <div>
                <dt>Результат 0%</dt>
                <dd>{totals.zero}</dd>
              </div>
              <div>
                <dt>Дни открыты</dt>
                <dd>{totals.open}</dd>
              </div>
              <div>
                <dt>Нет данных</dt>
                <dd>{totals.missing}</dd>
              </div>
              <div>
                <dt>Без обязательных задач</dt>
                <dd>{totals.without_required}</dd>
              </div>
              {totals.unscored > totals.without_required && (
                <div>
                  <dt>Без сохранённого итога</dt>
                  <dd>{totals.unscored - totals.without_required}</dd>
                </div>
              )}
            </dl>
          </Panel>
          <Panel title="Задачи">
            <div className="analytics-ring-row">
              <Ring
                value={possible ? (allFinished / possible) * 100 : null}
                label="Выполнение задач"
              />
              <dl className="analytics-pairs">
                <div>
                  <dt>Выполнено</dt>
                  <dd>{allFinished}</dd>
                </div>
                <div>
                  <dt>В том числе с опозданием</dt>
                  <dd>{totals.late}</dd>
                </div>
                <div>
                  <dt>Пропущено</dt>
                  <dd>{totals.missed}</dd>
                </div>
                <div>
                  <dt>Уважительные отмены</dt>
                  <dd>{totals.excused}</dd>
                </div>
                <div>
                  <dt>Ожидает</dt>
                  <dd>{totals.unfinished}</dd>
                </div>
              </dl>
            </div>
            <Trend points={data.trend} kind="tasks" />
          </Panel>
          <Panel title="Сравнение периодов">
            {data.previous ? (
              <Compare
                current={totals}
                prior={data.previous[1]}
                priorLabel={formatRange(data.previous[0])}
              />
            ) : (
              <p className="muted">Для «Всё время» предыдущего периода нет.</p>
            )}
            <h3 className="analytics-subheading">
              Карта дней · {formatDay(data.range.to).slice(3)}
            </h3>
            <Heatmap days={data.heatmap} />
          </Panel>
          <Panel title="Время по категориям" className="analytics-wide">
            {!data.categories.length ? (
              <p className="muted">В выбранных датах записей о времени нет.</p>
            ) : (
              <div className="analytics-table">
                <table>
                  <thead>
                    <tr>
                      <th>Категория</th>
                      <th>План</th>
                      <th>Факт</th>
                      <th>Доля известного времени</th>
                      <th>Выполнено</th>
                      <th>Пропущено</th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.categories.map((row) => (
                      <tr key={row.name}>
                        <th>{row.name}</th>
                        <td>{duration(row.planned)}</td>
                        <td>{duration(row.actual)}</td>
                        <td>
                          {row.actual !== null && timeTotal > 0 ? (
                            <meter
                              aria-label={
                                row.name + ", доля известного времени"
                              }
                              min={0}
                              max={timeTotal}
                              value={row.actual}
                              title={percent((row.actual / timeTotal) * 100)}
                            />
                          ) : (
                            "—"
                          )}
                        </td>
                        <td>{row.done + row.late}</td>
                        <td>{row.missed}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Panel>
          <Panel title="Пропуски">
            <Ranking title="Чаще всего" rows={data.missed_tasks} />
            <Ranking title="Причины" rows={data.reasons} />
          </Panel>
          <Panel title="Сон">
            <p>Плановых записей {data.sleep.planned}</p>
            <p>
              Подъём вовремя · {data.sleep.wake_on_time} из{" "}
              {data.sleep.wake_known} известных
            </p>
            <p>
              Отбой вовремя · {data.sleep.bed_on_time} из {data.sleep.bed_known}{" "}
              известных
            </p>
            <p>
              План {duration(data.sleep.planned_seconds)} · факт{" "}
              {duration(data.sleep.actual_seconds)}
            </p>
          </Panel>
          <StudyStatistics data={data.study} />
          <Panel title="Привычки и цели" className="analytics-wide">
            {data.habits.length > 0 && (
              <label className="planner-label">
                График привычки
                <select
                  aria-label="График привычки"
                  value={picked ? pickedHabit : ""}
                  onChange={(e) => {
                    setHabitError("");
                    setPickedHabit(e.target.value);
                  }}
                >
                  <option value="">Все привычки и цели</option>
                  {data.habits.map((row) => (
                    <option key={habitId(row)} value={habitId(row)}>
                      {row.title} · {habits[row.kind]}
                    </option>
                  ))}
                </select>
              </label>
            )}
            {!picked ? (
              <Trend points={data.trend} kind="goals" />
            ) : habitData?.report === data && habitData.id === pickedHabit ? (
              <Trend
                key={pickedHabit}
                points={habitData.buckets}
                kind="goals"
              />
            ) : habitError ? (
              <p role="alert">{habitError}</p>
            ) : (
              <p role="status">Загружаем график привычки…</p>
            )}
            {data.habits.length > 0 && (
              <div className="analytics-table">
                <table>
                  <thead>
                    <tr>
                      <th>Цель</th>
                      <th>Тип</th>
                      <th>Выполнено / предусмотрено</th>
                      <th>Известный прогресс</th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.habits.map((row, i) => (
                      <tr key={i}>
                        <th>{row.title}</th>
                        <td>{habits[row.kind]}</td>
                        <td>
                          {row.done} / {row.scheduled}
                        </td>
                        <td>
                          {row.kind === "duration"
                            ? duration(row.amount)
                            : row.amount === null
                              ? "—"
                              : formatNumber.format(row.amount)}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Panel>
          <Panel
            title="Достижения"
            className="analytics-wide"
            action={
              !badges ? (
                <Button
                  icon={Award}
                  disabled={badgeLoading}
                  onClick={() => void loadBadges()}
                >
                  Показать достижения
                </Button>
              ) : undefined
            }
          >
            {badgeError && <p role="alert">{badgeError}</p>}
            {badges && (
              <ul className="badge-grid">
                {badges.map((item) => (
                  <li key={item.key} data-earned={item.active}>
                    <Award size={18} aria-hidden="true" />
                    <div>
                      <strong>{item.title}</strong>
                      <p className="muted">
                        {item.active && item.earned_at !== null
                          ? new Date(item.earned_at * 1000).toLocaleDateString(
                              "ru-RU",
                            )
                          : item.earned_at !== null
                            ? "Пересчитано после исправления"
                            : "Ещё не получено"}
                      </p>
                    </div>
                  </li>
                ))}
              </ul>
            )}
          </Panel>
        </div>
      )}
    </>
  );
}

function StudyStatistics({data}: {data: Report["study"]}) {
  const active = data.trend.filter((row) => row.learning !== null || row.reading !== null);
  const ceiling = Math.max(1,...active.flatMap((row) => [row.learning ?? 0,row.reading ?? 0]));
  return <Panel title="Обучение и чтение" className="analytics-wide">
    <dl className="study-stat-total">
      <div><dt>Обучение</dt><dd>{duration(data.learning)} · {counted(data.lessons, ["занятие", "занятия", "занятий"])}</dd></div>
      <div><dt>Чтение</dt><dd>{duration(data.reading)} · {counted(data.readings, ["запись", "записи", "записей"])}</dd></div>
      <div><dt>Прочитано страниц</dt><dd>{data.pages ?? "—"}</dd></div>
      <div><dt>Завершено книг</dt><dd>{data.finished_books}</dd></div>
    </dl>
    {data.topics.length > 0 && <Ranking title="Изученные темы" rows={data.topics.map(([name,count]) => ({name,count}))} />}
    {active.length > 0 && <details className="study-stat-trend">
      <summary>Динамика времени по периодам</summary>
      <div className="analytics-table-wrap">
        <table className="analytics-table">
          <thead><tr><th>Период</th><th>Обучение</th><th>Чтение</th></tr></thead>
          <tbody>{active.map((row) => <tr key={row.from}>
            <th scope="row">{formatRange(row)}</th>
            <td><span className="study-stat-bar" aria-hidden="true" style={{width:`${(row.learning ?? 0)/ceiling*100}%`}} />
              {duration(row.learning)}</td>
            <td><span className="study-stat-bar reading" aria-hidden="true" style={{width:`${(row.reading ?? 0)/ceiling*100}%`}} />
              {duration(row.reading)}</td>
          </tr>)}</tbody>
        </table>
      </div>
    </details>}
  </Panel>;
}

function Ranking({
  title,
  rows,
}: {
  title: string;
  rows: Report["missed_tasks"];
}) {
  return (
    <section>
      <h3 className="analytics-subheading">{title}</h3>
      {rows.length ? (
        <dl className="analytics-pairs">
          {rows.map((row) => (
            <div key={row.name}>
              <dt>{row.name}</dt>
              <dd>{row.count}</dd>
            </div>
          ))}
        </dl>
      ) : (
        <p className="muted">Нет записей за период.</p>
      )}
    </section>
  );
}
function Compare({
  current,
  prior,
  priorLabel,
}: {
  current: Totals;
  prior: Totals;
  priorLabel: string;
}) {
  const delta =
    current.average !== null && prior.average !== null
      ? current.average - prior.average
      : null;
  return (
    <>
      <p className="muted">Предыдущий · {priorLabel}</p>
      <dl className="analytics-pairs">
        <div>
          <dt>Средняя дисциплина</dt>
          <dd>
            {percent(prior.average)} → {percent(current.average)}
            {delta === null
              ? ""
              : ` (${delta > 0 ? "+" : ""}${formatNumber.format(delta)} п. п.)`}
          </dd>
        </div>
        <div>
          <dt>Завершённые дни</dt>
          <dd>
            {prior.closed} → {current.closed}
          </dd>
        </div>
        <div>
          <dt>Успешные дни</dt>
          <dd>
            {prior.successful} → {current.successful}
          </dd>
        </div>
        <div>
          <dt>Выполненные задачи</dt>
          <dd>
            {prior.done + prior.late} → {current.done + current.late}
          </dd>
        </div>
      </dl>
    </>
  );
}
