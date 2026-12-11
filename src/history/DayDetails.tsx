import { useState } from "react";
import { CheckCircle2, Clock3, Pencil, Plus } from "lucide-react";
import { Button, Panel } from "../components";
import { FormDialog, TaskForm, field } from "../planner/forms";
import {
  kindNames,
  loadCatalog,
  optional,
  statusNames,
} from "../planner/model";
import type { Category, DayGoal, DayTask } from "../planner/model";
import CloseDay from "./CloseDay";
import {
  duration,
  historyAudit,
  historyChange,
  longDate,
  pending,
  percent,
  stamp,
  stampInput,
} from "./model";
import type { AuditEntry, HistoryDay } from "./model";

type Dialog =
  | { kind: "close" | "notes" }
  | { kind: "task"; task: DayTask; goal?: DayGoal }
  | { kind: "add"; categories: Category[] };
const band = (start: number | null, end: number | null, zone: string) =>
  start === null && end === null
    ? "—"
    : stamp(start, zone) + " → " + stamp(end, zone);

export default function DayDetails({
  day,
  today,
  onToday,
  onSaved,
}: {
  day: HistoryDay;
  today: string;
  onToday: () => void;
  onSaved: () => void;
}) {
  const [dialog, setDialog] = useState<Dialog | null>(null);
  const [error, setError] = useState("");
  const [audit, setAudit] = useState<AuditEntry[] | null>(null);
  const [more, setMore] = useState(true);
  const [reading, setReading] = useState(false);
  const goals = new Map(day.goals.map((goal) => [goal.task_id, goal]));
  const moves = new Map<string, HistoryDay["moves"]>();
  for (const move of day.moves) {
    const list = moves.get(move.task_id) ?? [];
    list.push(move);
    moves.set(move.task_id, list);
  }
  const closed = day.state === "closed";
  const stateTotals = Object.fromEntries(
    ["done", "late", "missed", "excused"].map((status) => [
      status,
      day.tasks.filter((task) => task.status === status).length,
    ]),
  );
  const unfinished = day.tasks.filter(pending).length;
  const close = () => setDialog(null);
  const refresh = () => {
    setAudit(null);
    setMore(true);
    onSaved();
  };
  async function add() {
    try {
      setDialog({ kind: "add", categories: (await loadCatalog()).categories });
    } catch (e) {
      setError(String(e));
    }
  }
  async function readAudit() {
    if (reading) return;
    setReading(true);
    try {
      const entries = await historyAudit(day.date, audit?.at(-1)?.id ?? null);
      setAudit((current) => [...(current ?? []), ...entries]);
      setMore(entries.length === 25);
    } catch (e) {
      setError(String(e));
    } finally {
      setReading(false);
    }
  }
  return (
    <>
      <Panel title={longDate(day.date)} className="history-result">
        <div className="history-result-balance">
          <div>
            <div className="history-result-state">
              {closed ? <CheckCircle2 size={17} /> : <Clock3 size={17} />}
              {closed ? "День завершён" : "День открыт"}
            </div>
            <p className="muted">
              {day.template_name ?? "Индивидуальный план"} · {day.timezone}
            </p>
          </div>
          {closed && (
            <div>
              <strong className="planner-score" data-testid="history-score">
                {percent(day.result?.score ?? null)}
              </strong>
              <p className="muted">
                {day.result?.score == null
                  ? "Нет результата дисциплины"
                  : day.result.target == null
                    ? "Итоговая дисциплина"
                    : "Итоговая дисциплина · цель " +
                      percent(day.result.target)}
              </p>
            </div>
          )}
        </div>
        <dl className="history-counts">
          <div>
            <dt>Вовремя</dt>
            <dd>{stateTotals.done}</dd>
          </div>
          <div>
            <dt>С опозданием</dt>
            <dd>{stateTotals.late}</dd>
          </div>
          <div>
            <dt>Пропущено</dt>
            <dd>{stateTotals.missed}</dd>
          </div>
          <div>
            <dt>Уважительные отмены</dt>
            <dd>{stateTotals.excused}</dd>
          </div>
          <div>
            <dt>Незавершённые</dt>
            <dd>{unfinished}</dd>
          </div>
        </dl>
        <p className="muted">
          Правила дня · {day.rules.on_time}/{day.rules.late}/{day.rules.missed}%
          · допуск {day.rules.grace_minutes} мин
        </p>
        {day.result && (
          <p className="muted">
            Итог от {stamp(day.result.recorded_at, day.timezone, true)} · версия{" "}
            {day.result.revision}
          </p>
        )}
        <div className="planner-actions">
          {!closed && (
            <Button
              variant="primary"
              onClick={() => setDialog({ kind: "close" })}
            >
              Завершить день
            </Button>
          )}
          {!closed && (
            <Button icon={Plus} onClick={() => void add()}>
              Добавить задачу дня
            </Button>
          )}
          {day.date === today && (
            <Button onClick={onToday}>Открыть мой день</Button>
          )}
        </div>
      </Panel>
      {error && (
        <p className="error-inline" role="alert">
          {error}
        </p>
      )}
      <Panel
        title="Заметка дня"
        action={
          <Button icon={Pencil} onClick={() => setDialog({ kind: "notes" })}>
            {day.notes ? "Изменить" : "Добавить"}
          </Button>
        }
      >
        <p className={day.notes ? "history-note" : "muted"}>
          {day.notes || "Заметки пока нет"}
        </p>
      </Panel>
      <Panel title="Распорядок и факты">
        {day.tasks.length === 0 && (
          <p className="muted">В записи дня нет задач и целей.</p>
        )}
        <ol className="planner-timeline">
          {day.tasks.map((task) => {
            const goal = goals.get(task.id);
            const history = moves.get(task.id) ?? [];
            return (
              <li className="planner-item history-fact" key={task.id}>
                <div className="planner-item-main">
                  <div className="history-fact-title">
                    <strong>{task.title}</strong>
                    <span>{statusNames[task.status]}</span>
                  </div>
                  <p className="muted">
                    {[
                      task.category_name,
                      goal && kindNames[goal.kind],
                      task.required ? "Обязательная" : "Необязательная",
                    ]
                      .filter(Boolean)
                      .join(" · ")}
                  </p>
                  {task.description && <p>{task.description}</p>}
                  <dl className="history-fact-times">
                    <div>
                      <dt>План</dt>
                      <dd>
                        {task.planned_start === null &&
                        task.planned_end === null &&
                        task.duration_minutes !== null
                          ? task.duration_minutes + " мин"
                          : band(
                              task.planned_start,
                              task.planned_end,
                              day.timezone,
                            )}
                      </dd>
                    </div>
                    <div>
                      <dt>Фактическое время</dt>
                      <dd>
                        {band(task.actual_start, task.actual_end, day.timezone)}
                      </dd>
                    </div>
                    {(task.study_seconds ?? task.actual_seconds) !== null && (
                      <div>
                        <dt>{task.study_seconds !== null ? "Факт занятия или чтения" : "Фактическая длительность"}</dt>
                        <dd>{duration(task.study_seconds ?? task.actual_seconds)}</dd>
                      </div>
                    )}
                    {task.event_at !== null && (
                      <div>
                        <dt>Выполнение</dt>
                        <dd>{stamp(task.event_at, day.timezone)}</dd>
                      </div>
                    )}
                    {task.marked_at !== null && (
                      <div>
                        <dt>Внесено</dt>
                        <dd>{stamp(task.marked_at, day.timezone, true)}</dd>
                      </div>
                    )}
                  </dl>
                  {task.sleep && (
                    <div className="history-sleep">
                      <p>
                        План сна ·{" "}
                        {band(
                          task.sleep.planned_bed,
                          task.sleep.planned_wake,
                          day.timezone,
                        )}
                      </p>
                      <p>
                        Фактический сон ·{" "}
                        {band(
                          task.sleep.actual_bed,
                          task.sleep.actual_wake,
                          day.timezone,
                        )}
                      </p>
                      <p>
                        Длительность сна ·{" "}
                        {duration(
                          task.sleep.actual_bed !== null &&
                            task.sleep.actual_wake !== null
                            ? task.sleep.actual_wake - task.sleep.actual_bed
                            : null,
                        )}
                      </p>
                    </div>
                  )}
                  {goal && <GoalFact goal={goal} />}
                  {task.subtasks.length > 0 && (
                    <ul className="history-subtasks">
                      {task.subtasks.map((part) => (
                        <li key={part.id}>
                          {part.completed ? "✓ " : "○ "}
                          {part.title}
                        </li>
                      ))}
                    </ul>
                  )}
                  {task.reason && (
                    <p className="history-note">Причина · {task.reason}</p>
                  )}
                  {task.comment && (
                    <p className="history-note">Комментарий · {task.comment}</p>
                  )}
                  {history.length > 0 && (
                    <details className="planner-details">
                      <summary>Переносы ({history.length})</summary>
                      <ol>
                        {history.map((move, index) => (
                          <li key={index}>
                            {band(move.old_start, move.old_end, day.timezone)} →{" "}
                            {band(move.new_start, move.new_end, day.timezone)}
                            <p className="muted">
                              {stamp(move.moved_at, day.timezone, true)} ·{" "}
                              {move.reason}
                            </p>
                          </li>
                        ))}
                      </ol>
                    </details>
                  )}
                  <Button
                    icon={Pencil}
                    onClick={() => setDialog({ kind: "task", task, goal })}
                  >
                    Уточнить факты
                  </Button>
                </div>
              </li>
            );
          })}
        </ol>
      </Panel>
      <Panel
        title="Журнал изменений"
        action={
          audit === null ? (
            <Button disabled={reading} onClick={() => void readAudit()}>
              Показать журнал
            </Button>
          ) : undefined
        }
      >
        {audit?.length === 0 && (
          <p className="muted">Для этого дня записей в журнале нет.</p>
        )}
        {audit && (
          <ol className="history-audit">
            {audit.map((entry) => (
              <li key={entry.id}>
                <strong>{entry.reason}</strong>
                <p className="muted">
                  {stamp(entry.recorded_at, day.timezone, true)}
                </p>
                <details>
                  <summary>Предыдущее и новое значения</summary>
                  <dl>
                    <div>
                      <dt>Было</dt>
                      <dd>
                        <AuditValue value={entry.before} zone={day.timezone} />
                      </dd>
                    </div>
                    <div>
                      <dt>Стало</dt>
                      <dd>
                        <AuditValue value={entry.after} zone={day.timezone} />
                      </dd>
                    </div>
                  </dl>
                </details>
              </li>
            ))}
          </ol>
        )}
        {audit && more && (
          <Button disabled={reading} onClick={() => void readAudit()}>
            Показать ещё
          </Button>
        )}
      </Panel>
      {dialog?.kind === "close" && (
        <CloseDay
          date={day.date}
          initial={day}
          onClose={close}
          onSaved={refresh}
        />
      )}
      {dialog?.kind === "notes" && (
        <FormDialog
          title="Заметка дня"
          onClose={close}
          save={async (values) => {
            await historyChange({
              op: "correct_notes",
              date: day.date,
              revision: day.revision,
              notes: field(values, "notes"),
              reason: field(values, "reason"),
            });
            refresh();
          }}
        >
          <label>
            Заметка
            <textarea name="notes" rows={5} defaultValue={day.notes} />
          </label>
          <label>
            Причина изменения
            <input name="reason" required />
          </label>
        </FormDialog>
      )}
      {dialog?.kind === "task" && (
        <CorrectTask
          day={day}
          task={dialog.task}
          goal={dialog.goal}
          onClose={close}
          onSaved={refresh}
        />
      )}
      {dialog?.kind === "add" && (
        <TaskForm
          today={day.date}
          categories={dialog.categories}
          onClose={close}
          save={async (task) => {
            await historyChange({ op: "add_task", date: day.date, task });
            refresh();
          }}
        />
      )}
    </>
  );
}

function GoalFact({ goal }: { goal: DayGoal }) {
  if (goal.kind === "check")
    return (
      <p>
        Прогресс цели ·{" "}
        {goal.progress[0] === 1 ? "Есть отметка" : "Ожидает отметки"}
      </p>
    );
  if (goal.kind === "duration")
    return (
      <p>
        Прогресс цели · {duration(goal.progress[0] ?? 0)} /{" "}
        {duration(goal.target_seconds)}
      </p>
    );
  if (goal.kind === "quantity")
    return (
      <p>
        Прогресс цели · {goal.progress[0] ?? 0} / {goal.target_count}{" "}
        {goal.unit}
      </p>
    );
  return (
    <ul className="history-subtasks">
      {goal.parts.map((part, i) => (
        <li key={i}>
          {part.title} · {goal.progress[i] ?? 0} / {part.target}
        </li>
      ))}
    </ul>
  );
}

function AuditValue({ value, zone }: { value: unknown; zone: string }) {
  if (value === null || value === undefined) return "—";
  if (typeof value !== "object") return String(value);
  const record = value as Record<string, unknown>;
  const candidate = record.task ?? record;
  if (
    candidate &&
    typeof candidate === "object" &&
    "status" in candidate &&
    "title" in candidate
  ) {
    const task = candidate as Record<string, unknown>;
    const readStamp = (key: string) =>
      typeof task[key] === "number" ? stamp(task[key], zone, true) : "—";
    return (
      <ul className="history-subtasks">
        <li>{String(task.title)}</li>
        <li>
          Статус · {statusNames[String(task.status)] ?? String(task.status)}
        </li>
        <li>Начало · {readStamp("actual_start")}</li>
        <li>Окончание · {readStamp("actual_end")}</li>
        <li>Выполнение · {readStamp("event_at")}</li>
        <li>Внесено · {readStamp("marked_at")}</li>
        {typeof task.reason === "string" && task.reason && (
          <li>Причина · {task.reason}</li>
        )}
        {typeof task.comment === "string" && task.comment && (
          <li>Комментарий · {task.comment}</li>
        )}
        {Array.isArray(record.goal_progress) && (
          <li>Прогресс · {record.goal_progress.join(" / ")}</li>
        )}
        {typeof task.sleep === "object" && task.sleep !== null && (
          <li>
            Сон · <AuditValue value={task.sleep} zone={zone} />
          </li>
        )}
      </ul>
    );
  }
  if ("actual_bed" in record || "actual_wake" in record) {
    const time = (entry: unknown) =>
      typeof entry === "number" ? stamp(entry, zone, true) : "—";
    return (
      <span>
        {time(record.actual_bed)} → {time(record.actual_wake)}
      </span>
    );
  }
  return (
    <pre>
      {JSON.stringify(
        value,
        (name, data) =>
          name === "status" && typeof data === "string"
            ? (statusNames[data] ?? data)
            : data,
        2,
      )}
    </pre>
  );
}

function CorrectTask({
  day,
  task,
  goal,
  onClose,
  onSaved,
}: {
  day: HistoryDay;
  task: DayTask;
  goal?: DayGoal;
  onClose: () => void;
  onSaved: () => void;
}) {
  const [status, setStatus] = useState(task.status);
  const fact = (name: string, label: string, value: number | null) => (
    <label key={name}>
      {label}
      <input
        name={name}
        type="datetime-local"
        step={1}
        defaultValue={stampInput(value, day.timezone)}
      />
    </label>
  );
  const completion = ["complete", "done", "late"].includes(status);
  return (
    <FormDialog
      title="Уточнить факты"
      wide
      onClose={onClose}
      submit={
        day.state === "closed" ? "Сохранить и пересчитать" : "Сохранить факты"
      }
      save={async (values) => {
        const read = (name: string) => optional(field(values, name));
        const goal_values = goal
          ? goal.kind === "check"
            ? [values.has("checked-goal") ? 1 : 0]
            : values.getAll("goal-value").map(Number)
          : null;
        await historyChange({
          op: "correct_task",
          date: day.date,
          id: task.id,
          revision: task.revision,
          facts: {
            status,
            outcome_reason: read("outcome"),
            reason: field(values, "reason"),
            comment: field(values, "comment"),
            actual_start: read("start"),
            actual_end: read("end"),
            event_at: read("event"),
            sleep_bed: read("bed"),
            sleep_wake: read("wake"),
            fold: read("fold"),
            goal_values,
          },
        });
        onSaved();
      }}
    >
      <p>
        {task.title} · {day.timezone}
      </p>
      <label>
        Статус
        <select
          name="status"
          value={status}
          onChange={(e) => setStatus(e.target.value)}
        >
          {Object.entries(statusNames).map(([value, name]) => (
            <option value={value} key={value}>
              {name}
            </option>
          ))}
          <option value="complete">
            Определить по фактическому времени выполнения
          </option>
        </select>
      </label>
      {(status === "missed" ||
        status === "excused" ||
        status === "rescheduled") && (
        <label>
          Причина статуса
          <input
            name="outcome"
            defaultValue={task.reason ?? ""}
            required={
              status === "excused" || (task.required && status === "missed")
            }
          />
        </label>
      )}
      <div className="planner-fields">
        {fact("start", "Фактическое начало", task.actual_start)}
        {fact("end", "Фактическое окончание", task.actual_end)}
        {completion && fact("event", "Фактическое выполнение", task.event_at)}
        {task.sleep && fact("bed", "Фактический отбой", task.sleep.actual_bed)}
        {task.sleep &&
          fact("wake", "Фактический подъём", task.sleep.actual_wake)}
        <label>
          При переводе часов
          <select name="fold">
            <option value="">Запросить уточнение</option>
            <option value="earlier">Раннее время</option>
            <option value="later">Позднее время</option>
          </select>
        </label>
      </div>
      {goal?.kind === "check" && (
        <label className="planner-check">
          <input
            name="checked-goal"
            type="checkbox"
            defaultChecked={goal.progress[0] === 1}
          />
          Отметка выполнения цели
        </label>
      )}
      {goal?.kind === "quantity" && (
        <label>
          Фактическое количество {goal.unit ?? ""}
          <input
            name="goal-value"
            type="number"
            step="any"
            min={0}
            required
            defaultValue={goal.progress[0] ?? 0}
          />
        </label>
      )}
      {goal?.kind === "duration" && (
        <label>
          Фактическая длительность цели, сек
          <input
            name="goal-value"
            type="number"
            min={0}
            required
            defaultValue={goal.progress[0] ?? 0}
          />
        </label>
      )}
      {goal?.kind === "composite" && (
        <fieldset className="planner-details">
          <legend>Фактический прогресс</legend>
          {goal.parts.map((part, i) => (
            <label key={i}>
              {part.title} · цель {part.target}
              <input
                name="goal-value"
                type="number"
                step="any"
                min={0}
                required
                defaultValue={goal.progress[i] ?? 0}
              />
            </label>
          ))}
        </fieldset>
      )}
      <label>
        Комментарий
        <textarea name="comment" rows={2} defaultValue={task.comment} />
      </label>
      <label>
        Причина исправления
        <textarea name="reason" rows={2} required />
      </label>
    </FormDialog>
  );
}
