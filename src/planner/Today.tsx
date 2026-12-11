import { lazy, Suspense, useEffect, useLayoutEffect, useRef, useState } from "react";
import { BookOpen, CalendarDays, CheckCircle2, Plus, Target } from "lucide-react";
import { Button, Empty, PageHeader, Panel } from "../components";
import { FormDialog, TaskForm, checked, field } from "./forms";
import {
  dayChange,
  emptyTask,
  kindNames,
  loadCatalog,
  loadDay,
  localDay,
  optional,
  statusNames,
  time,
} from "./model";
import type { Category, DayGoal, DayTask, DayView, Task } from "./model";
import { duration as studyDuration } from "../study/model";
import type { TaskSeed } from "../study/model";
import type { Target as DesktopTarget } from "../system/model";

type Dialog =
  | { kind: "edit"; task?: DayTask }
  | { kind: "delete" | "status" | "move" | "sleep" | "study" | "notify-complete"; task: DayTask }
  | { kind: "progress" | "adjust"; goal: DayGoal };
const CloseDay = lazy(() => import("../history/CloseDay"));
const StudyLink = lazy(() => import("../study/forms").then((module) => ({default:module.TaskLinkForm})));

function draftFrom(task: DayTask): Task {
  const endDate =
    task.planned_end === null
      ? task.day
      : localDay(new Date(task.planned_end * 1000));
  const startDate =
    task.planned_start === null
      ? task.day
      : localDay(new Date(task.planned_start * 1000));
  return {
    ...emptyTask,
    id: task.id,
    title: task.title,
    description: task.description,
    category: task.category,
    required: task.required,
    start: time(task.planned_start) || null,
    end: time(task.planned_end) || null,
    end_day_offset: endDate > startDate ? 1 : 0,
    point_event: task.point_event,
    wake_day: Boolean(task.sleep),
    parallel: task.parallel,
    grace_minutes: task.grace_minutes,
    duration_minutes: task.duration_minutes,
    comment: task.comment,
    color: task.color,
    icon: task.icon,
    subtasks: task.subtasks.map((s) => s.title),
    reminders: task.reminders,
  };
}
function localDateTime(stamp: number | null) {
  return stamp === null
    ? ""
    : localDay(new Date(stamp * 1000)) + "T" + time(stamp);
}
const unresolved = (s: string) =>
  ["pending", "active", "rescheduled"].includes(s);

export default function Today({
  date,
  zone,
  visible,
  lite,
  preview = false,
  onBuilder,
  onGoals,
  onHistory,
  onStudy,
  desktopTarget,
}: {
  date: string;
  zone: string;
  visible: boolean;
  lite: boolean;
  preview?: boolean;
  onBuilder: () => void;
  onGoals: () => void;
  onHistory: () => void;
  onStudy: (seed: TaskSeed) => void;
  desktopTarget?:DesktopTarget;
}) {
  const [day, setDay] = useState<DayView>();
  const [categories, setCategories] = useState<Category[]>([]);
  const [dialog, setDialog] = useState<Dialog | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [closing, setClosing] = useState(false);
  const handledTarget = useRef<DesktopTarget>(undefined);
  const confirmationId = dialog?.kind === "notify-complete" ? dialog.task.id : null;
  useEffect(() => {
    if (!confirmationId) return;
    const heading = document.getElementById("system-confirm-title");
    heading?.closest(".system-confirm")?.scrollIntoView({ block: "nearest", behavior: "instant" });
    heading?.focus({ preventScroll: true });
  }, [confirmationId]);
  useEffect(() => {
    if (!day || !desktopTarget?.task || handledTarget.current === desktopTarget) return;
    const task = day.tasks.find((item) => item.id === desktopTarget.task);
    if (!task) return;
    handledTarget.current = desktopTarget;
    if (desktopTarget.confirm && unresolved(task.status) && task.goal_id === null) {
      setDialog({ kind: "notify-complete", task });
    } else {
      document.getElementById("task-" + task.id)?.scrollIntoView({ block: "center" });
    }
  }, [day, desktopTarget]);
  useLayoutEffect(() => {
    if (day && !performance.getEntriesByName("life-control:ui-ready").length) {
      performance.mark("life-control:ui-ready");
    }
  }, [day]);
  useEffect(() => {
    let active = true;
    void loadDay(preview)
      .then((next) => {
        if (active) setDay(next);
      })
      .catch((e) => {
        if (active) setError(String(e));
      });
    return () => {
      active = false;
    };
  }, [date, visible, zone, preview]);
  function edit(task?: DayTask) {
    void loadCatalog()
      .then((value) => {
        setCategories(value.categories);
        setDialog({ kind: "edit", task });
      })
      .catch((e) => setError(String(e)));
  }
  async function save(action: Record<string, unknown>) {
    await dayChange(action);
    setDay(await loadDay());
  }
  async function quick(action: Record<string, unknown>) {
    if (busy) return;
    setError("");
    setBusy(true);
    try {
      await save(action);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  const close = () => setDialog(null);
  async function completeFromNotification(task:DayTask){
    if(busy)return;
    setBusy(true);
    setError("");
    try {
      await save({action:"status",id:task.id,revision:task.revision,status:"complete",reason:null});
      close();
    }catch(cause){setError(String(cause));}
    finally{setBusy(false);}
  }
  if (day?.state === "closed")
    return (
      <>
        <PageHeader
          eyebrow="ЕЖЕДНЕВНЫЙ ПЛАН"
          title="Мой день"
          description="Итог дня сохранён в истории."
        />
        <Panel title="День завершён">
          <Button variant="primary" icon={CheckCircle2} onClick={onHistory}>
            Открыть итог
          </Button>
        </Panel>
      </>
    );
  const tasks = day?.tasks.filter((task) => !task.goal_id) ?? [];
  const goalTasks = new Map(
    day?.tasks.filter((task) => task.goal_id).map((task) => [task.id, task]),
  );
  let marker = -Infinity;
  const conflict = tasks.some((task) => {
    if (
      task.parallel ||
      task.planned_start === null ||
      !unresolved(task.status)
    )
      return false;
    const overlap = task.planned_start < marker;
    marker = Math.max(
      marker,
      task.planned_end ?? task.planned_start,
      task.planned_start + 1,
    );
    return overlap;
  });
  return (
    <>
      <PageHeader
        eyebrow="ЕЖЕДНЕВНЫЙ ПЛАН"
        title="Мой день"
        description={new Date(
          (day?.date ?? date) + "T12:00",
        ).toLocaleDateString("ru-RU", {
          weekday: "long",
          day: "numeric",
          month: "long",
        })}
        action={
          <div className="planner-actions">
            <Button
              variant="primary"
              icon={Plus}
              data-guide-target="today"
              onClick={() => edit()}
              disabled={!day}
            >
              Добавить на сегодня
            </Button>
            <Button
              icon={CheckCircle2}
              disabled={!day}
              data-guide-target="close"
              onClick={() => setClosing(true)}
            >
              Завершить день
            </Button>
          </div>
        }
      />
      {dialog?.kind==="notify-complete" && <section className="panel system-confirm" aria-labelledby="system-confirm-title">
        <h2 id="system-confirm-title" tabIndex={-1}>
          Подтвердить выполнение
        </h2>
        <p>{dialog.task.title}</p>
        <div className="planner-actions">
          <Button type="button" disabled={busy} onClick={close}>Отмена</Button>
          <Button type="button" variant="primary" icon={CheckCircle2} disabled={busy}
            onClick={()=>void completeFromNotification(dialog.task)}>
            Отметить выполненной
          </Button>
        </div>
      </section>}
      {closing && (
        <Suspense fallback={<p role="status">Загружаем завершение дня…</p>}>
          <CloseDay
            key={date}
            date={date}
            onClose={() => setClosing(false)}
            onSaved={onHistory}
          />
        </Suspense>
      )}
      {error && (
        <p className="error-inline" role="alert">
          {error}
        </p>
      )}
      {day && (
        <>
          <div className="planner-summary">
            <Panel title="Предварительная дисциплина">
              <strong className="planner-score">
                {day.score === null
                  ? "—"
                  : Math.round(day.score * 10) / 10 + "%"}
              </strong>
              <p>
                Обязательные выполнены {day.completed_required} из{" "}
                {day.required}
              </p>
              <p>
                Всего выполнено {day.completed} · ожидает {day.waiting}
              </p>
              <p>
                Пропущено {day.missed} · уважительно {day.excused}
              </p>
            </Panel>
            <Panel title="Время и задачи">
              <Current tasks={tasks} visible={visible} lite={lite} />
            </Panel>
          </div>
          <Panel
            title="Расписание"
            action={<Button onClick={onBuilder}>Открыть конструктор</Button>}
          >
            {conflict && (
              <p className="error-inline" role="status">
                В плане есть пересечение задач. Измените время или разрешите
                параллельность.
              </p>
            )}
            {tasks.length ? (
              <ol className="planner-timeline">
                {tasks.map((task) => (
                  <li key={task.id} id={"task-"+task.id} className="planner-item">
                    <span className="planner-time">
                      {time(task.planned_start) || "Без времени"}
                      {task.planned_end !== null && !task.point_event
                        ? " – " + time(task.planned_end)
                        : ""}
                    </span>
                    <div className="planner-item-main">
                      <strong>
                        <span
                          className="planner-symbol"
                          aria-hidden="true"
                          style={{ color: task.color ?? undefined }}
                        >
                          •
                        </span>
                        {task.title}
                      </strong>
                      <p className="muted">
                        {[
                          statusNames[task.status],
                          task.category_name,
                          task.required ? "Обязательная" : "Необязательная",
                          task.day !== day.date ? "Из предыдущего дня" : null,
                        ]
                          .filter(Boolean)
                          .join(" · ")}
                      </p>
                      {task.description && <p>{task.description}</p>}
                      {task.comment && <p>{task.comment}</p>}
                      {task.reason && <p className="muted">{task.reason}</p>}
                      {task.study_seconds !== null && <p className="study-time-summary">
                        План {studyDuration(task.planned_start !== null && task.planned_end !== null
                          ? task.planned_end-task.planned_start : task.duration_minutes === null ? null : task.duration_minutes*60)}
                        {" · Факт занятия или чтения "}{studyDuration(task.study_seconds)}
                      </p>}
                      {(task.actual_start !== null ||
                        task.actual_end !== null ||
                        task.marked_at !== null) && (
                        <p className="muted">
                          {[
                            task.actual_start !== null
                              ? "Начато " + time(task.actual_start)
                              : "",
                            task.actual_end !== null
                              ? "Закончено " + time(task.actual_end)
                              : "",
                            task.actual_seconds !== null && task.study_seconds === null
                              ? "Длительность " +
                                Math.floor(task.actual_seconds / 60) +
                                " мин"
                              : "",
                            task.marked_at !== null
                              ? "Отметка " + time(task.marked_at)
                              : "",
                          ]
                            .filter(Boolean)
                            .join(" · ")}
                        </p>
                      )}
                      {task.subtasks.map((subtask) => (
                        <label key={subtask.id} className="planner-check">
                          <input
                            type="checkbox"
                            checked={subtask.completed}
                            disabled={busy}
                            onChange={(e) =>
                              void quick({
                                action: "subtask",
                                id: subtask.id,
                                completed: e.target.checked,
                              })
                            }
                          />
                          {subtask.title}
                        </label>
                      ))}
                      <div className="planner-actions">
                        {unresolved(task.status) && (
                          <>
                            {task.actual_start === null && (
                              <Button
                                disabled={busy}
                                onClick={() =>
                                  void quick({
                                    action: "status",
                                    id: task.id,
                                    status: "active",
                                    reason: null,
                                    revision: task.revision,
                                  })
                                }
                              >
                                Начать
                              </Button>
                            )}
                            <Button
                              variant="primary"
                              disabled={busy}
                              onClick={() =>
                                void quick({
                                  action: "status",
                                  id: task.id,
                                  status: "complete",
                                  reason: null,
                                  revision: task.revision,
                                })
                              }
                            >
                              Выполнено
                            </Button>
                            <Button
                              onClick={() => setDialog({ kind: "move", task })}
                            >
                              Перенести
                            </Button>
                            {task.day === day.date &&
                              task.status !== "active" && (
                                <Button onClick={() => edit(task)}>
                                  Изменить сегодня
                                </Button>
                              )}
                          </>
                        )}
                        <Button
                          onClick={() => setDialog({ kind: "status", task })}
                        >
                          {unresolved(task.status)
                            ? "Пропуск"
                            : "Исправить отметку"}
                        </Button>
                        {task.sleep && (
                          <Button
                            onClick={() => setDialog({ kind: "sleep", task })}
                          >
                            Отметить сон
                          </Button>
                        )}
                        {!task.sleep && <Button icon={BookOpen} onClick={() => setDialog({kind:"study",task})}>
                          Обучение и чтение
                        </Button>}
                        {task.day === day.date && task.status === "pending" && (
                          <Button
                            variant="ghost"
                            onClick={() => setDialog({ kind: "delete", task })}
                          >
                            Удалить
                          </Button>
                        )}
                      </div>
                    </div>
                  </li>
                ))}
              </ol>
            ) : (
              <Empty
                compact
                icon={CalendarDays}
                title="Сегодня ещё нет задач"
                description="Добавьте задачу на сегодня или настройте недельный шаблон."
              />
            )}
          </Panel>
          <Panel
            title="Привычки и цели"
            action={<Button onClick={onGoals}>Управлять целями</Button>}
          >
            {day.goals.length ? (
              <ul className="planner-flat">
                {day.goals.map((goal) => {
                  const task = goalTasks.get(goal.task_id);
                  return (
                    <li key={goal.id} id={"task-"+goal.task_id} className="planner-item">
                      <div className="planner-item-main">
                        <strong>{goal.title}</strong>
                        <p className="muted">
                          {[
                            kindNames[goal.kind],
                            statusNames[goal.status],
                            goal.required ? "Обязательная" : "Необязательная",
                          ].join(" · ")}
                        </p>
                        <p>{describeProgress(goal)}</p>
                        {goal.kind === "duration" && task?.study_seconds != null && <p>Подтверждённое занятие · {studyDuration(task.study_seconds)}</p>}
                        {task?.reason && <p className="muted">{task.reason}</p>}
                        <div className="planner-actions">
                          {goal.kind === "duration" && task && <Button icon={BookOpen} onClick={() => setDialog({kind:"study",task})}>
                            Обучение и чтение
                          </Button>}
                          {goal.kind === "duration" && task?.study_seconds != null && goal.target_seconds != null &&
                            task.study_seconds >= goal.target_seconds && unresolved(goal.status) &&
                            <Button variant="primary" disabled={busy} onClick={() => void quick({action:"confirm_study_goal",id:goal.id})}>
                              Подтвердить по занятию
                            </Button>}
                          <Button
                            variant="primary"
                            disabled={
                              busy ||
                              goal.status === "missed" ||
                              goal.status === "excused"
                            }
                            onClick={() => {
                              if (
                                goal.kind === "check" &&
                                unresolved(goal.status)
                              )
                                void quick({
                                  action: "progress",
                                  id: goal.id,
                                  values: [1],
                                  intervals: null,
                                });
                              else setDialog({ kind: "progress", goal });
                            }}
                          >
                            {goal.kind === "check" && unresolved(goal.status)
                              ? "Выполнено"
                              : "Записать прогресс"}
                          </Button>
                          {goal.kind !== "check" && (
                            <Button
                              onClick={() =>
                                setDialog({ kind: "adjust", goal })
                              }
                            >
                              Изменить нагрузку сегодня
                            </Button>
                          )}
                          {task && (
                            <Button
                              onClick={() =>
                                setDialog({ kind: "status", task })
                              }
                            >
                              {unresolved(task.status)
                                ? "Пропуск"
                                : "Исправить отметку"}
                            </Button>
                          )}
                        </div>
                      </div>
                    </li>
                  );
                })}
              </ul>
            ) : (
              <Empty
                compact
                icon={Target}
                title="На сегодня нет целей"
                description="Создайте цель и выберите дни её повторения."
              />
            )}
          </Panel>
        </>
      )}
      {!day && !error && <p role="status">Загружаем расписание дня…</p>}
      {dialog?.kind === "study" && <Suspense fallback={<p role="status">Загружаем настройки связи…</p>}>
        <StudyLink id={dialog.task.id} title={dialog.task.title} template={false} close={close}
          openStudy={(subject) => onStudy({id:dialog.task.id,title:dialog.task.title,day:dialog.task.day,subject})} />
      </Suspense>}
      {dialog?.kind === "edit" && day && (
        <TaskForm
          task={dialog.task ? draftFrom(dialog.task) : undefined}
          today={day.date}
          categories={categories}
          onClose={close}
          save={(task) =>
            save({ action: "save_task", id: dialog.task?.id ?? null, task })
          }
        />
      )}
      {dialog?.kind === "delete" && (
        <FormDialog
          title="Удалить задачу из дня"
          onClose={close}
          submit="Удалить"
          save={() => save({ action: "delete_task", id: dialog.task.id })}
        >
          <p>Удалить «{dialog.task.title}» из сегодняшнего расписания?</p>
        </FormDialog>
      )}
      {dialog?.kind === "status" && (
        <FormDialog
          title="Статус выполнения"
          onClose={close}
          save={(values) =>
            save({
              action: "status",
              id: dialog.task.id,
              revision: dialog.task.revision,
              status: field(values, "status"),
              reason: optional(field(values, "reason")),
            })
          }
        >
          <label>
            Статус
            <select
              name="status"
              defaultValue={
                unresolved(dialog.task.status) ? "missed" : "pending"
              }
            >
              <option value="missed">Пропущено</option>
              <option value="excused">Уважительный пропуск</option>
              {!unresolved(dialog.task.status) && (
                <option value="pending">Ожидает</option>
              )}
              {!unresolved(dialog.task.status) && !dialog.task.goal_id && (
                <>
                  <option value="done">Выполнено</option>
                  <option value="late">С опозданием</option>
                </>
              )}
            </select>
          </label>
          <label>
            Причина
            <textarea name="reason" required rows={3} />
          </label>
        </FormDialog>
      )}
      {dialog?.kind === "move" && (
        <FormDialog
          title="Перенести задачу"
          onClose={close}
          save={(values) =>
            save({
              action: "move",
              id: dialog.task.id,
              revision: dialog.task.revision,
              start: field(values, "start"),
              end: dialog.task.point_event
                ? field(values, "start")
                : field(values, "end"),
              overnight: checked(values, "overnight"),
              parallel: checked(values, "parallel"),
              fold: optional(field(values, "fold")),
              reason: field(values, "reason"),
            })
          }
        >
          <div className="planner-fields">
            <label>
              Новое начало
              <input
                name="start"
                type="time"
                required
                defaultValue={time(dialog.task.planned_start)}
              />
            </label>
            {!dialog.task.point_event && (
              <label>
                Новое окончание
                <input
                  name="end"
                  type="time"
                  required
                  defaultValue={time(dialog.task.planned_end)}
                />
              </label>
            )}
          </div>
          {!dialog.task.point_event && (
            <label className="planner-check">
              <input
                name="overnight"
                type="checkbox"
                defaultChecked={draftFrom(dialog.task).end_day_offset === 1}
              />
              Окончание на следующий день
            </label>
          )}
          <label className="planner-check">
            <input
              name="parallel"
              type="checkbox"
              defaultChecked={dialog.task.parallel}
            />
            Разрешить пересечения
          </label>
          <Fold />
          <label>
            Причина переноса
            <textarea name="reason" rows={2} required />
          </label>
        </FormDialog>
      )}
      {dialog?.kind === "sleep" && dialog.task.sleep && (
        <FormDialog
          title="Фактическое время сна"
          onClose={close}
          save={(values) =>
            save({
              action: "sleep",
              id: dialog.task.id,
              bed: optional(field(values, "bed")),
              wake: optional(field(values, "wake")),
              fold: optional(field(values, "fold")),
            })
          }
        >
          <p className="muted">Оставьте неизвестные отметки пустыми.</p>
          <label>
            Лёг спать
            <input
              type="datetime-local"
              name="bed"
              defaultValue={localDateTime(dialog.task.sleep.actual_bed)}
            />
          </label>
          <label>
            Проснулся
            <input
              type="datetime-local"
              name="wake"
              defaultValue={localDateTime(dialog.task.sleep.actual_wake)}
            />
          </label>
          <Fold />
        </FormDialog>
      )}
      {dialog?.kind === "progress" && (
        <GoalProgress
          goal={dialog.goal}
          onClose={close}
          save={(values, intervals) =>
            save({ action: "progress", id: dialog.goal.id, values, intervals })
          }
        />
      )}
      {dialog?.kind === "adjust" && (
        <FormDialog
          title="Изменить нагрузку на сегодня"
          onClose={close}
          save={(values) => {
            const { id, kind } = dialog.goal;
            const reason = field(values, "reason");
            if (kind === "composite")
              return save({
                action: "adjust_parts",
                id,
                targets: values.getAll("target").map(Number),
                reason,
              });
            const amount = Number(field(values, "target"));
            return save({
              action: "adjust",
              id,
              target: kind === "duration" ? Math.round(amount * 60) : amount,
              reason,
            });
          }}
        >
          {dialog.goal.kind === "composite" ? (
            dialog.goal.parts.map((part, i) => (
              <label key={i}>
                {part.title}
                <input
                  name="target"
                  type="number"
                  step="any"
                  min="0.01"
                  required
                  defaultValue={part.target}
                />
              </label>
            ))
          ) : (
            <label>
              {dialog.goal.kind === "duration"
                ? "Новая длительность, мин"
                : "Новое количество"}
              <input
                name="target"
                type="number"
                step="any"
                min="0.01"
                required
                defaultValue={
                  dialog.goal.kind === "duration"
                    ? (dialog.goal.target_seconds ?? 0) / 60
                    : (dialog.goal.target_count ?? "")
                }
              />
            </label>
          )}
          <label>
            Причина изменения
            <textarea name="reason" rows={2} required />
          </label>
        </FormDialog>
      )}
    </>
  );
}

function Fold() {
  return (
    <label>
      При переводе часов
      <select name="fold">
        <option value="">Запросить уточнение</option>
        <option value="earlier">Раннее время</option>
        <option value="later">Позднее время</option>
      </select>
    </label>
  );
}
function Current({
  tasks,
  visible,
  lite,
}: {
  tasks: DayTask[];
  visible: boolean;
  lite: boolean;
}) {
  const [now, setNow] = useState(() => Date.now() / 1000);
  useEffect(() => {
    if (!visible) return;
    const timer = window.setInterval(
      () => setNow(Date.now() / 1000),
      lite ? 60_000 : 15_000,
    );
    return () => window.clearInterval(timer);
  }, [visible, lite]);
  const current: string[] = [];
  let next: DayTask | undefined;
  for (const task of tasks) {
    if (!unresolved(task.status) || task.planned_start === null) continue;
    if (
      task.planned_start <= now &&
      now <
        (task.planned_end ?? task.planned_start) + (task.point_event ? 60 : 0)
    )
      current.push(task.title);
    if (
      task.planned_start > now &&
      (!next || task.planned_start < (next.planned_start ?? Infinity))
    )
      next = task;
  }
  return (
    <>
      <DayClock visible={visible} lite={lite} />
      <p>
        {current.length
          ? "Сейчас · " + current.join(", ")
          : "Сейчас нет запланированных задач"}
      </p>
      {next && (
        <p>
          Далее · {next.title} · через{" "}
          {Math.ceil(((next.planned_start ?? now) - now) / 60)} мин
        </p>
      )}
    </>
  );
}
function DayClock({ visible, lite }: { visible: boolean; lite: boolean }) {
  const [stamp, setStamp] = useState(() => Date.now() / 1000);
  useEffect(() => {
    if (!visible) return;
    const timer = window.setInterval(
      () => setStamp(Date.now() / 1000),
      lite ? 60_000 : 1000,
    );
    return () => window.clearInterval(timer);
  }, [visible, lite]);
  const label = time(stamp);
  return (
    <div
      className="day-clock"
      role="timer"
      aria-label={"Местное время " + label}
      aria-live="off"
    >
      <strong aria-hidden="true">{label}</strong>
      <span aria-hidden="true">
        {!lite && (
          <>
            {String(Math.floor(stamp) % 60).padStart(2, "0")} <i />
          </>
        )}
        МЕСТНОЕ ВРЕМЯ
      </span>
    </div>
  );
}
function describeProgress(goal: DayGoal) {
  if (goal.kind === "check")
    return goal.progress[0] ? "Отметка сделана" : "Ожидает отметки";
  if (goal.kind === "composite")
    return goal.parts
      .map(
        (part, i) =>
          part.title + " " + (goal.progress[i] ?? 0) + "/" + part.target,
      )
      .join(" · ");
  if (goal.kind === "duration")
    return (
      (goal.progress[0] ?? 0) / 60 +
      " / " +
      (goal.target_seconds ?? 0) / 60 +
      " мин"
    );
  return (
    (goal.progress[0] ?? 0) +
    " / " +
    goal.target_count +
    (goal.unit ? " " + goal.unit : "")
  );
}
function GoalProgress({
  goal,
  onClose,
  save,
}: {
  goal: DayGoal;
  onClose: () => void;
  save: (
    values: number[],
    intervals: [number, number][] | null,
  ) => Promise<unknown>;
}) {
  const [byIntervals, setByIntervals] = useState(false);
  const fields =
    goal.kind === "composite"
      ? goal.parts
      : [
          {
            title:
              goal.kind === "duration"
                ? "Фактическая длительность, мин"
                : "Фактическое количество",
            target: goal.target_count ?? 0,
          },
        ];
  return (
    <FormDialog
      title={goal.title}
      onClose={onClose}
      save={(values) => {
        if (byIntervals) {
          const entries = field(values, "intervals")
            .split("\n")
            .filter((line) => line.trim());
          const intervals = entries.map((line): [number, number] => {
            const [start, end, extra] = line.trim().split(/\s+/);
            const iso = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}(?:Z|[+-]\d{2}:\d{2})$/;
            if (!start || !end || extra || !iso.test(start) || !iso.test(end))
              throw Error(
                "Укажи начало и конец каждого интервала с часовым смещением.",
              );
            const stamps = [
              Date.parse(start) / 1000,
              Date.parse(end) / 1000,
            ] as [number, number];
            if (!stamps.every(Number.isFinite))
              throw Error("Проверь даты и время интервалов.");
            return stamps;
          });
          if (!intervals.length) throw Error("Добавь хотя бы один интервал.");
          return save([], intervals);
        }
        return save(
          goal.kind === "check"
            ? [values.has("done") ? 1 : 0]
            : values
                .getAll("value")
                .map((value) =>
                  goal.kind === "duration"
                    ? Math.round(Number(value) * 60)
                    : Number(value),
                ),
          null,
        );
      }}
    >
      {goal.kind === "duration" && (
        <label className="planner-check">
          <input
            type="checkbox"
            checked={byIntervals}
            onChange={(e) => setByIntervals(e.target.checked)}
          />
          Посчитать по интервалам
        </label>
      )}
      {byIntervals ? (
        <label>
          Начало и конец через пробел, по интервалу на строку
          <textarea
            name="intervals"
            rows={4}
            required
            placeholder="2030-01-07T09:00+03:00 2030-01-07T09:20+03:00"
          />
          <span className="muted">
            Совпадающие минуты учитываются один раз. Введённые интервалы
            заменяют итоговую длительность за день.
          </span>
        </label>
      ) : goal.kind === "check" ? (
        <label className="planner-check">
          <input
            name="done"
            type="checkbox"
            defaultChecked={goal.progress[0] === 1}
          />
          Отметка выполнения
        </label>
      ) : (
        fields.map((item, i) => (
          <label key={i}>
            {item.title}
            <input
              name="value"
              type="number"
              min={0}
              step="any"
              required
              defaultValue={
                (goal.progress[i] ?? 0) / (goal.kind === "duration" ? 60 : 1)
              }
            />
          </label>
        ))
      )}
    </FormDialog>
  );
}
