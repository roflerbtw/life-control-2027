import { useEffect, useState } from "react";
import { Flag, Plus, Target } from "lucide-react";
import { Button, Empty, PageHeader, Panel } from "../components";
import { duration, percent } from "../history/model";
import { FormDialog, field } from "../planner/forms";
import { loadCatalog } from "../planner/model";
import type { Goal } from "../planner/model";
import { Ring, Trend } from "./charts";
import {
  changePlan,
  formatDay,
  formatNumber,
  plans,
  secondsMetric,
  viewPlan,
} from "./model";
import type { MarathonView, Metric, Objective, Plan } from "./model";

const stateNames = {
  draft: "Черновик",
  active: "Запущен",
  completed: "Завершён",
  ended_early: "Завершён досрочно",
  cancelled: "Отменён",
};
const metrics: Record<Metric, string> = {
  manual: "Ручной учёт",
  goal_count: "Количество из цели",
  goal_seconds: "Время из цели",
  habit_days: "Дни выполнения привычки",
  learning_seconds: "Подтверждённое обучение",
  reading_seconds: "Подтверждённое чтение",
};
const transitions: Record<string, string> = {
  start: "Запустить",
  finish: "Завершить",
  end_early: "Завершить досрочно",
  cancel: "Отменить марафон",
};
type Dialog =
  | { kind: "edit"; plan?: MarathonView; goals: Goal[] }
  | { kind: "transition"; action: string }
  | { kind: "record"; objective: Objective };
function span(start: string, end: string) {
  return Math.round((Date.parse(end) - Date.parse(start)) / 86_400_000) + 1;
}
function endDate(start: string, days: number) {
  const date = new Date(start + "T12:00Z");
  date.setUTCDate(date.getUTCDate() + days - 1);
  if (!Number.isFinite(date.getTime()) || date.getUTCFullYear() > 9999)
    throw Error("Проверь даты и продолжительность.");
  return date.toISOString().slice(0, 10);
}
const quantity = (objective: Objective, value: number | null) =>
  value === null
    ? "—"
    : secondsMetric(objective.metric)
      ? duration(value)
      : formatNumber.format(value) + " " + objective.unit;

export default function Marathons({
  today,
  zone,
}: {
  today: string;
  zone: string;
}) {
  const [all, setAll] = useState<Plan[]>();
  const [selected, setSelected] = useState("");
  const [chosen, setChosen] = useState<MarathonView>();
  const [revision, setRevision] = useState(0);
  const [dialog, setDialog] = useState<Dialog | null>(null);
  const [error, setError] = useState("");
  useEffect(() => {
    let active = true;
    void plans()
      .then((items) => {
        if (!active) return;
        setAll(items);
        setSelected((id) =>
          items.some((item) => item.id === id) ? id : (items[0]?.id ?? ""),
        );
      })
      .catch((e) => {
        if (active) setError(String(e));
      });
    return () => {
      active = false;
    };
  }, [revision]);
  useEffect(() => {
    if (!selected) return;
    let active = true;
    void viewPlan(selected, zone)
      .then((value) => {
        if (active) setChosen(value);
      })
      .catch((e) => {
        if (active) setError(String(e));
      });
    return () => {
      active = false;
    };
  }, [selected, revision, today, zone]);
  async function edit(plan?: MarathonView) {
    try {
      setDialog({ kind: "edit", plan, goals: (await loadCatalog()).goals });
    } catch (e) {
      setError(String(e));
    }
  }
  async function save(command: Record<string, unknown>) {
    setError("");
    const id = await changePlan(command);
    setSelected(id);
    setRevision((n) => n + 1);
  }
  const current = chosen?.id === selected ? chosen : undefined;
  const hasPlan = !!current;
  const active = current?.state === "active";
  const seal = current?.state === "draft";
  const close = () => setDialog(null);
  return (
    <>
      <PageHeader
        eyebrow="ПЛАН И ПРОГРЕСС"
        title="Марафоны"
        description="Задай свой срок и отслеживай подтверждённый прогресс."
        action={
          <Button variant="primary" icon={Plus} data-guide-target="marathons" onClick={() => void edit()}>
            Новый марафон
          </Button>
        }
      />
      {error && (
        <p className="error-inline" role="alert">
          {error}
        </p>
      )}
      {all && all.length === 0 && (
        <Panel>
          <Empty
            icon={Flag}
            compact
            title="Марафонов пока нет"
            description="Создай марафон, выбери срок и добавь цели."
          />
        </Panel>
      )}
      {all && all.length > 0 && (
        <Panel title="Мои марафоны">
          <label className="planner-label">
            Открыть марафон
            <select
              aria-label="Открыть марафон"
              value={selected}
              onChange={(e) => setSelected(e.target.value)}
            >
              {all.map((plan) => (
                <option key={plan.id} value={plan.id}>
                  {plan.title} · {stateNames[plan.state]} ·{" "}
                  {formatDay(plan.starts_on)}
                </option>
              ))}
            </select>
          </label>
        </Panel>
      )}
      {hasPlan && (
        <div className="analytics-dashboard" data-testid="marathon-view">
          <Panel title={current.title} className="analytics-wide">
            <div className="analytics-main-grid">
              <div className="analytics-score">
                <p className="muted">
                  {stateNames[current.state]} · {formatDay(current.starts_on)} –{" "}
                  {formatDay(current.ends_on)}
                </p>
                <strong className="analytics-number">
                  {percent(current.stats?.average ?? null)}
                </strong>
                <p>
                  Средняя итоговая дисциплина · цель {percent(current.target)}
                </p>
                {current.description && (
                  <p className="history-note">{current.description}</p>
                )}
                <div className="planner-actions">
                  {(active || seal) && (
                    <Button onClick={() => void edit(current)}>Изменить</Button>
                  )}
                  {seal && (
                    <Button
                      variant="primary"
                      onClick={() =>
                        setDialog({ kind: "transition", action: "start" })
                      }
                    >
                      Запустить
                    </Button>
                  )}
                  {active && today >= current.ends_on && (
                    <Button
                      variant="primary"
                      onClick={() =>
                        setDialog({ kind: "transition", action: "finish" })
                      }
                    >
                      Завершить
                    </Button>
                  )}
                  {active &&
                    today >= current.starts_on &&
                    today < current.ends_on && (
                      <Button
                        onClick={() =>
                          setDialog({ kind: "transition", action: "end_early" })
                        }
                      >
                        Завершить досрочно
                      </Button>
                    )}
                  {(active || seal) && (
                    <Button
                      variant="ghost"
                      onClick={() =>
                        setDialog({ kind: "transition", action: "cancel" })
                      }
                    >
                      Отменить марафон
                    </Button>
                  )}
                </div>
              </div>
              <Trend points={current.trend} kind="score" />
            </div>
            <div className="analytics-ring-row marathon-tally">
              <Ring
                value={(current.elapsed_days / current.total_days) * 100}
                label="Календарный прогресс"
              />
              <dl className="analytics-kpis">
                <div>
                  <dt>Календарный день</dt>
                  <dd>
                    {current.calendar_day} / {current.total_days}
                  </dd>
                </div>
                <div>
                  <dt>Осталось по плану</dt>
                  <dd>{current.days_left}</dd>
                </div>
                <div>
                  <dt>Завершено дней</dt>
                  <dd>{current.stats?.closed ?? 0}</dd>
                </div>
                <div>
                  <dt>Успешных дней</dt>
                  <dd>{current.stats?.successful ?? 0}</dd>
                </div>
                <div>
                  <dt>Текущая серия</dt>
                  <dd>{current.current_streak}</dd>
                </div>
                <div>
                  <dt>Лучшая серия</dt>
                  <dd>{current.best_streak}</dd>
                </div>
              </dl>
            </div>
          </Panel>
          <Panel title="Цели марафона" className="analytics-wide">
            {!current.objectives.length && (
              <p className="muted">Дополнительных целей нет.</p>
            )}
            <ul className="planner-flat">
              {current.objectives.map((objective) => (
                <li className="planner-item" key={objective.id}>
                  <div className="planner-item-main">
                    <strong>{objective.title}</strong>
                    <p className="muted">
                      {metrics[objective.metric]} · факт{" "}
                      {quantity(objective, objective.value)} · цель{" "}
                      {quantity(objective, objective.target)}
                      {objective.upper_target !== undefined
                        ? " – " + quantity(objective, objective.upper_target)
                        : ""}
                    </p>
                    {objective.value !== null && (
                      <meter
                        aria-label={objective.title + ", доля нижней цели"}
                        min={0}
                        max={objective.target}
                        value={Math.min(objective.target, objective.value)}
                      />
                    )}
                  </div>
                  {active &&
                    today >= current.starts_on &&
                    objective.metric === "manual" && (
                      <Button
                        icon={Target}
                        onClick={() => setDialog({ kind: "record", objective })}
                      >
                        Внести факт
                      </Button>
                    )}
                </li>
              ))}
            </ul>
          </Panel>
          {current.log.length > 0 && (
            <Panel title="История изменений" className="analytics-wide">
              <ul className="planner-flat">
                {current.log.map((row, i) => (
                  <li key={i} className="planner-item">
                    {row.reason}{" "}
                    <span className="muted">
                      {new Date(row.at * 1000).toLocaleString("ru-RU")}
                    </span>
                  </li>
                ))}
              </ul>
            </Panel>
          )}
        </div>
      )}
      {dialog?.kind === "edit" && (
        <PlanEditor
          today={today}
          plan={dialog.plan}
          goals={dialog.goals}
          onClose={close}
          save={(draft, reason) =>
            save({
              op: "save",
              id: dialog.plan?.id ?? null,
              revision: dialog.plan?.revision ?? null,
              draft,
              reason,
            })
          }
        />
      )}
      {dialog?.kind === "transition" && current && (
        <FormDialog
          title={transitions[dialog.action]}
          onClose={close}
          submit={transitions[dialog.action]}
          save={(values) =>
            save({
              op: "transition",
              id: current.id,
              revision: current.revision,
              action: dialog.action,
              reason: field(values, "reason") || null,
            })
          }
        >
          <p>{current.title}</p>
          {(dialog.action === "cancel" || dialog.action === "end_early") && (
            <label>
              Причина
              <textarea name="reason" required rows={2} />
            </label>
          )}
          {dialog.action === "start" && (
            <p className="muted">
              Календарь учитывает только факты в выбранных датах.
            </p>
          )}
        </FormDialog>
      )}
      {dialog?.kind === "record" && current && (
        <FormDialog
          title="Внести фактический прогресс"
          onClose={close}
          save={(values) =>
            save({
              op: "record",
              id: current.id,
              revision: current.revision,
              objective: dialog.objective.id,
              date: field(values, "date"),
              amount: Number(field(values, "amount")),
              reason: field(values, "reason"),
            })
          }
        >
          <p>{dialog.objective.title}</p>
          <label>
            Дата
            <input
              type="date"
              name="date"
              min={current.starts_on}
              max={current.ends_on < today ? current.ends_on : today}
              defaultValue={current.ends_on < today ? current.ends_on : today}
              required
            />
          </label>
          <label>
            Факт за эту дату, {dialog.objective.unit}
            <input name="amount" type="number" step="any" min={0} required />
          </label>
          <label>
            Источник или причина изменения
            <input name="reason" required />
          </label>
        </FormDialog>
      )}
    </>
  );
}

function PlanEditor({
  today,
  plan,
  goals,
  onClose,
  save,
}: {
  today: string;
  plan?: MarathonView;
  goals: Goal[];
  onClose: () => void;
  save: (
    draft: Record<string, unknown>,
    reason: string | null,
  ) => Promise<unknown>;
}) {
  const lengths = [7, 21, 30, 60, 90];
  const initial = plan ? span(plan.starts_on, plan.ends_on) : 21;
  const [length, setLength] = useState(
    lengths.includes(initial) ? String(initial) : "custom",
  );
  const [objects, setObjects] = useState(() =>
    (plan?.objectives ?? []).map((spec, key) => ({ spec, key })),
  );
  const [serial, setSerial] = useState(objects.length);
  const active = plan?.state === "active";
  const frozen = active && plan.starts_on <= today;
  return (
    <FormDialog
      wide
      title={plan ? "Настроить марафон" : "Новый марафон"}
      onClose={onClose}
      save={(values) => {
        const start = field(values, "starts");
        const days =
          length === "custom" ? Number(field(values, "days")) : Number(length);
        const objectives = objects.map(({ spec, key }) => {
          const read = (part: string) => field(values, part + "-" + key);
          const metric = (read("metric") || spec.metric) as Metric;
          const multiplier = secondsMetric(metric) ? 3600 : 1;
          return {
            id: spec.id,
            title: read("title"),
            metric,
            goal_id:
              active && spec.id ? spec.goal_id : read("goal") || undefined,
            target: Number(read("goal-target")) * multiplier,
            upper_target: read("upper")
              ? Number(read("upper")) * multiplier
              : undefined,
            unit:
              active && spec.id
                ? spec.unit
                : secondsMetric(metric)
                  ? "с"
                  : metric === "habit_days"
                    ? "дн."
                    : read("unit"),
          };
        });
        return save(
          {
            title: field(values, "name"),
            description: field(values, "description"),
            starts_on: start,
            ends_on: endDate(start, days),
            target: Number(field(values, "target")),
            objectives,
          },
          field(values, "reason") || null,
        );
      }}
    >
      <label>
        Название
        <input name="name" required defaultValue={plan?.title ?? ""} />
      </label>
      <label>
        Описание
        <textarea
          name="description"
          rows={2}
          defaultValue={plan?.description ?? ""}
        />
      </label>
      <div className="planner-fields">
        <label>
          Начало
          <input
            type="date"
            name="starts"
            required
            readOnly={frozen}
            defaultValue={plan?.starts_on ?? today}
          />
        </label>
        <label>
          Продолжительность
          <select
            value={length}
            disabled={frozen}
            onChange={(e) => setLength(e.target.value)}
          >
            {lengths.map((days) => (
              <option key={days} value={days}>
                {days} дней
              </option>
            ))}
            <option value="custom">Свой срок</option>
          </select>
        </label>
        {length === "custom" && (
          <label>
            Дней
            <input
              type="number"
              name="days"
              required
              readOnly={frozen}
              min={1}
              defaultValue={initial}
            />
          </label>
        )}
        <label>
          Цель дисциплины, %
          <input
            type="number"
            name="target"
            min={0}
            max={100}
            step="any"
            required
            defaultValue={plan?.target ?? 90}
          />
        </label>
      </div>
      {objects.map(({ spec, key }) => (
        <ObjectiveFields
          key={key}
          index={key}
          spec={spec}
          goals={goals}
          frozen={active && Boolean(spec.id)}
          remove={
            active && spec.id
              ? undefined
              : () =>
                  setObjects((old) => old.filter((item) => item.key !== key))
          }
        />
      ))}
      <Button
        type="button"
        onClick={() => {
          setObjects((old) => [
            ...old,
            {
              key: serial,
              spec: {
                title: "",
                metric: "manual",
                target: 1,
                unit: "",
                value: null,
              },
            },
          ]);
          setSerial(serial + 1);
        }}
      >
        Добавить цель марафона
      </Button>
      {active && (
        <label>
          Причина изменения
          <input name="reason" required />
        </label>
      )}
    </FormDialog>
  );
}
function ObjectiveFields({
  index,
  spec,
  goals,
  frozen,
  remove,
}: {
  index: number;
  spec: Objective;
  goals: Goal[];
  frozen: boolean;
  remove?: () => void;
}) {
  const [metric, setMetric] = useState<Metric>(spec.metric);
  const linked = ["goal_count", "goal_seconds", "habit_days"].includes(metric);
  const legal = goals.filter((goal) =>
    metric === "goal_seconds"
      ? goal.kind === "duration"
      : metric === "goal_count"
        ? ["quantity", "composite"].includes(goal.kind)
        : true,
  );
  const time = secondsMetric(metric);
  const scale = time ? 3600 : 1;
  return (
    <fieldset className="planner-details marathon-fields">
      <legend>Дополнительная цель</legend>
      <div className="planner-fields">
        <label>
          Название цели
          <input name={"title-" + index} required defaultValue={spec.title} />
        </label>
        <label>
          Источник
          <select
            name={"metric-" + index}
            value={metric}
            disabled={frozen}
            onChange={(e) => setMetric(e.target.value as Metric)}
          >
            {Object.entries(metrics).map(([v, name]) => (
              <option key={v} value={v}>
                {name}
              </option>
            ))}
          </select>
        </label>
        {linked && (
          <label>
            Связанная привычка или цель
            <select
              name={"goal-" + index}
              key={metric}
              required
              disabled={frozen}
              defaultValue={spec.goal_id ?? ""}
            >
              <option value="">Выбери цель</option>
              {legal.map((goal) => (
                <option key={goal.id} value={goal.id}>
                  {goal.title}
                </option>
              ))}
              {spec.goal_id &&
                !legal.some((goal) => goal.id === spec.goal_id) && (
                  <option value={spec.goal_id}>Ранее выбранная цель</option>
                )}
            </select>
          </label>
        )}
        {!time && metric !== "habit_days" && (
          <label>
            Единица
            <input
              name={"unit-" + index}
              required
              readOnly={frozen}
              defaultValue={spec.unit}
            />
          </label>
        )}
        <label>
          {time ? "Цель, ч" : "Значение цели"}
          <input
            name={"goal-target-" + index}
            key={metric + "-target"}
            type="number"
            min="0.00001"
            step="any"
            required
            defaultValue={spec.target / scale}
          />
        </label>
        <label>
          {time ? "Верхняя граница, ч" : "Верхняя граница"}
          <input
            name={"upper-" + index}
            key={metric + "-upper"}
            type="number"
            min="0.00001"
            step="any"
            defaultValue={
              spec.upper_target === undefined ? "" : spec.upper_target / scale
            }
          />
        </label>
      </div>
      {remove && (
        <Button type="button" onClick={remove}>
          Убрать цель
        </Button>
      )}
    </fieldset>
  );
}
