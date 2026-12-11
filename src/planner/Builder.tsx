import { lazy, Suspense, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  CalendarDays,
  Download,
  FolderPlus,
  GripVertical,
  Plus,
  Upload,
} from "lucide-react";
import { Button, Empty, PageHeader, Panel } from "../components";
import { FormDialog, TaskForm, Weekdays, field, selectedDays } from "./forms";
import {
  allDays,
  change,
  emptyTask,
  loadCatalog,
  loadTasks,
  optional,
  weekdays,
} from "./model";
import type { Catalog, Category, Schedule, Task } from "./model";

type Dialog =
  | { kind: "schedule"; schedule?: Schedule; copy?: boolean }
  | { kind: "task"; task?: Task; from?: string }
  | { kind: "study"; task: Task }
  | { kind: "category"; category?: Category }
  | { kind: "delete"; label: string; op: Record<string, unknown> }
  | { kind: "remove-category"; category: Category };
const StudyLink = lazy(() => import("../study/forms").then((module) => ({default:module.TaskLinkForm})));

export default function Builder({
  onImport,
  revision,
  fromWelcome,
}: {
  onImport: () => void;
  revision: number;
  fromWelcome: boolean;
}) {
  const [catalog, setCatalog] = useState<Catalog>();
  const [tasks, setTasks] = useState<Task[]>([]);
  const [selected, setSelected] = useState("");
  const [loaded, setLoaded] = useState("");
  const [day, setDay] = useState(() => ((new Date().getDay() + 6) % 7) + 1);
  const [dialog, setDialog] = useState<Dialog | null>(() =>
    fromWelcome ? { kind: "schedule" } : null,
  );
  const [order, setOrder] = useState("manual");
  const [category, setCategory] = useState("");
  const [error, setError] = useState("");
  const [pending, setPending] = useState(false);
  const drag = useRef<string | null>(null);
  const schedule = catalog?.schedules.find((s) => s.id === selected);
  const reorderable =
    order === "manual" && !category && loaded === selected && !pending;
  const displayed = useMemo(() => {
    const list = tasks.filter(
      (task) =>
        !category ||
        (category === "none" ? !task.category : task.category === category),
    );
    if (order === "time")
      list.sort((a, b) =>
        (a.start ?? "99:99").localeCompare(b.start ?? "99:99"),
      );
    if (order === "name")
      list.sort((a, b) => a.title.localeCompare(b.title, "ru"));
    return list;
  }, [tasks, category, order]);
  useEffect(() => {
    let active = true;
    void loadCatalog()
      .then((next) => {
        if (!active) return;
        setCatalog(next);
        setSelected((id) =>
          next.schedules.some((s) => s.id === id)
            ? id
            : (next.schedules.find((s) => s.weekdays.includes(day))?.id ?? ""),
        );
      })
      .catch((e) => {
        if (active) setError(String(e));
      });
    return () => {
      active = false;
    };
  }, [revision, day]);
  useEffect(() => {
    if (!selected) return;
    let active = true;
    void loadTasks(selected)
      .then((next) => {
        if (active) {
          setTasks(next);
          setLoaded(selected);
        }
      })
      .catch((e) => {
        if (active) setError(String(e));
      });
    return () => {
      active = false;
    };
  }, [selected, revision]);

  async function mutate(command: Record<string, unknown>, useResult = false) {
    const result = await change(command);
    const next = await loadCatalog();
    setCatalog(next);
    const nextId = useResult
      ? (result ?? "")
      : next.schedules.some((s) => s.id === selected)
        ? selected
        : (next.schedules.find((s) => s.weekdays.includes(day))?.id ?? "");
    setSelected(nextId);
    if (nextId) {
      setTasks(await loadTasks(nextId));
      setLoaded(nextId);
    }
  }
  async function move(id: string, before: string | null) {
    if (!reorderable || id === before) return;
    setPending(true);
    setError("");
    try {
      await mutate({ op: "reorder_task", schedule: selected, id, before });
    } catch (e) {
      setError(String(e));
    } finally {
      setPending(false);
    }
  }
  async function download(id: string | null) {
    try {
      const output = await invoke<string>("planner_export", { schedule: id });
      const url = URL.createObjectURL(
        new Blob([output], { type: "application/json" }),
      );
      const link = document.createElement("a");
      link.href = url;
      link.download = "life-control-template.json";
      document.body.append(link);
      link.click();
      link.remove();
      window.setTimeout(() => URL.revokeObjectURL(url), 60_000);
    } catch (e) {
      setError(String(e));
    }
  }
  const close = () => setDialog(null);
  return (
    <>
      <PageHeader
        eyebrow="ПЛАНИРОВАНИЕ"
        title="Конструктор"
        description="Настройте расписание на каждый день недели."
        action={
          <Button
            variant="primary"
            icon={Plus}
            data-guide-target="schedule"
            onClick={() => setDialog({ kind: "schedule" })}
          >
            Создать шаблон
          </Button>
        }
      />
      {error && (
        <p className="error-inline" role="alert">
          {error}
        </p>
      )}
      <Panel title="Шаблоны недели">
        <div className="planner-week" aria-label="Дни недели">
          {weekdays.map((label, index) => (
            <Button
              key={label}
              variant={day === index + 1 ? "primary" : "secondary"}
              aria-pressed={day === index + 1}
              onClick={() => {
                setDay(index + 1);
                setSelected(
                  catalog?.schedules.find((s) => s.weekdays.includes(index + 1))
                    ?.id ?? "",
                );
              }}
            >
              {label}
            </Button>
          ))}
        </div>
        <label className="planner-label">
          Открытый шаблон
          <select
            value={selected}
            onChange={(e) => setSelected(e.target.value)}
          >
            <option value="">Не выбран</option>
            {catalog?.schedules.map((s) => (
              <option value={s.id} key={s.id}>
                {s.name}
                {s.weekdays.length
                  ? " · " + s.weekdays.map((i) => weekdays[i - 1]).join(", ")
                  : " · без назначения"}
              </option>
            ))}
          </select>
        </label>
        <div className="planner-actions">
          <Button icon={Upload} onClick={onImport}>
            Импорт JSON
          </Button>
          <Button icon={Download} onClick={() => void download(null)}>
            Экспорт всех
          </Button>
          {schedule && (
            <>
              <Button onClick={() => setDialog({ kind: "schedule", schedule })}>
                Название и дни
              </Button>
              <Button
                onClick={() =>
                  setDialog({ kind: "schedule", schedule, copy: true })
                }
              >
                Дублировать шаблон
              </Button>
              <Button onClick={() => void download(schedule.id)}>
                Экспорт шаблона
              </Button>
              <Button
                variant="ghost"
                onClick={() =>
                  setDialog({
                    kind: "delete",
                    label: schedule.name,
                    op: { op: "delete_schedule", id: schedule.id },
                  })
                }
              >
                Удалить шаблон
              </Button>
            </>
          )}
        </div>
      </Panel>
      {schedule ? (
        <Panel
          title={schedule.name}
          action={
            <Button
              variant="primary"
              icon={Plus}
              data-guide-target="task"
              onClick={() => setDialog({ kind: "task" })}
            >
              Добавить задачу
            </Button>
          }
        >
          <div className="planner-fields">
            <label>
              Порядок
              <select value={order} onChange={(e) => setOrder(e.target.value)}>
                <option value="manual">Ручной</option>
                <option value="time">По времени</option>
                <option value="name">По названию</option>
              </select>
            </label>
            <label>
              Категория
              <select
                value={category}
                onChange={(e) => setCategory(e.target.value)}
              >
                <option value="">Все категории</option>
                <option value="none">Без категории</option>
                {catalog?.categories.map((c) => (
                  <option key={c.id} value={c.id}>
                    {c.name}
                  </option>
                ))}
              </select>
            </label>
          </div>
          {loaded !== selected ? (
            <p role="status">Загружаем задачи…</p>
          ) : displayed.length ? (
            <ol className="planner-timeline">
              {displayed.map((task, i) => (
                <li
                  key={task.id}
                  className="planner-item"
                  draggable={reorderable}
                  onDragStart={(event) => {
                    drag.current = task.id;
                    event.dataTransfer.setData("text/plain", task.id);
                    event.dataTransfer.effectAllowed = "move";
                  }}
                  onDragEnd={() => {
                    drag.current = null;
                  }}
                  onDragOver={(event) => {
                    if (reorderable && drag.current) event.preventDefault();
                  }}
                  onDrop={(event) => {
                    if (!drag.current) return;
                    event.preventDefault();
                    const id = drag.current;
                    drag.current = null;
                    void move(id, task.id);
                  }}
                >
                  <span className="planner-time">
                    {task.start
                      ? task.start +
                        (task.end && !task.point_event
                          ? " – " + task.end
                          : "") +
                        (task.end_day_offset ? " +1 день" : "")
                      : "Без времени"}
                  </span>
                  <div className="planner-item-main">
                    <strong>
                      <TaskSymbol
                        color={
                          task.color ??
                          catalog?.categories.find(
                            (c) => c.id === task.category,
                          )?.color
                        }
                        icon={
                          task.icon ??
                          catalog?.categories.find(
                            (c) => c.id === task.category,
                          )?.icon
                        }
                      />
                      {task.title}
                    </strong>
                    <p className="muted">
                      {[
                        task.once_on ??
                          task.weekdays.map((d) => weekdays[d - 1]).join(", "),
                        catalog?.categories.find((c) => c.id === task.category)
                          ?.name,
                        task.required ? "Обязательная" : "Необязательная",
                        task.parallel ? "Параллельная" : null,
                      ]
                        .filter(Boolean)
                        .join(" · ")}
                    </p>
                    <div className="planner-actions">
                      <Button onClick={() => setDialog({ kind: "task", task })}>
                        Изменить
                      </Button>
                      <Button onClick={() => setDialog({kind:"study",task})}>Связать с обучением</Button>
                      <Button
                        onClick={() =>
                          setDialog({
                            kind: "task",
                            task: { ...task, id: "" },
                            from: selected,
                          })
                        }
                      >
                        Дублировать
                      </Button>
                      <Button
                        variant="ghost"
                        onClick={() =>
                          setDialog({
                            kind: "delete",
                            label: task.title,
                            op: {
                              op: "delete_task",
                              schedule: selected,
                              id: task.id,
                            },
                          })
                        }
                      >
                        Удалить
                      </Button>
                      {order === "manual" && !category && (
                        <>
                          <Button
                            aria-label={"Изменить порядок " + task.title}
                            title="Стрелки вверх и вниз меняют порядок задач"
                            icon={GripVertical}
                            onKeyDown={(event) => {
                              if (event.key === "ArrowUp") {
                                event.preventDefault();
                                if (i > 0)
                                  void move(task.id, displayed[i - 1].id);
                              }
                              if (event.key === "ArrowDown") {
                                event.preventDefault();
                                if (i < displayed.length - 1)
                                  void move(
                                    task.id,
                                    displayed[i + 2]?.id ?? null,
                                  );
                              }
                            }}
                          >
                            Порядок
                          </Button>
                          <Button
                            aria-label={"Поднять " + task.title}
                            disabled={i === 0}
                            onClick={() =>
                              void move(task.id, displayed[i - 1].id)
                            }
                          >
                            ↑
                          </Button>
                          <Button
                            aria-label={"Опустить " + task.title}
                            disabled={i === displayed.length - 1}
                            onClick={() =>
                              void move(task.id, displayed[i + 2]?.id ?? null)
                            }
                          >
                            ↓
                          </Button>
                        </>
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
              title={
                category
                  ? "Нет задач в этой категории"
                  : "В шаблоне пока нет задач"
              }
              description="Укажите время или оставьте задачу гибкой."
            />
          )}
        </Panel>
      ) : (
        <Panel>
          <Empty
            compact
            icon={CalendarDays}
            title="Для этого дня не выбран шаблон"
            description="Создайте шаблон или назначьте этот день в настройках существующего."
          />
        </Panel>
      )}
      <Panel
        title="Категории"
        action={
          <div className="planner-actions">
            <Button
              onClick={() =>
                void mutate({ op: "add_default_categories" }).catch((e) =>
                  setError(String(e)),
                )
              }
            >
              Добавить стандартные
            </Button>
            <Button
              icon={FolderPlus}
              onClick={() => setDialog({ kind: "category" })}
            >
              Добавить категорию
            </Button>
          </div>
        }
      >
        <ul className="planner-flat">
          {catalog?.categories.map((c) => (
            <li key={c.id} className="planner-actions">
              <strong>
                <TaskSymbol color={c.color} icon={c.icon} />
                {c.name}
              </strong>
              <Button
                onClick={() => setDialog({ kind: "category", category: c })}
              >
                Изменить
              </Button>
              <Button
                variant="ghost"
                onClick={() =>
                  setDialog({ kind: "remove-category", category: c })
                }
              >
                Удалить
              </Button>
            </li>
          ))}
        </ul>
        {!catalog?.categories.length && (
          <p className="muted">Категории помогают фильтровать задачи.</p>
        )}
      </Panel>
      {dialog?.kind === "study" && <Suspense fallback={<p role="status">Загружаем настройки связи…</p>}>
        <StudyLink id={dialog.task.id} title={dialog.task.title} template close={close} />
      </Suspense>}
      {dialog?.kind === "schedule" && (
        <FormDialog
          title={
            dialog.copy
              ? "Дублировать шаблон"
              : dialog.schedule
                ? "Настроить шаблон"
                : "Новый шаблон"
          }
          onClose={close}
          save={(values) =>
            dialog.copy
              ? mutate(
                  {
                    op: "copy_schedule",
                    id: dialog.schedule?.id,
                    name: field(values, "name"),
                  },
                  true,
                )
              : mutate(
                  {
                    op: "save_schedule",
                    id: dialog.schedule?.id ?? null,
                    name: field(values, "name"),
                    weekdays: selectedDays(values),
                  },
                  true,
                )
          }
        >
          <label>
            Название шаблона
            <input
              name="name"
              required
              maxLength={400}
              defaultValue={
                dialog.copy
                  ? dialog.schedule?.name + " (копия)"
                  : (dialog.schedule?.name ?? "")
              }
            />
          </label>
          {!dialog.copy && (
            <>
              <Weekdays initial={dialog.schedule?.weekdays ?? [day]} />
              <p className="muted">
                На выбранных днях будет применяться этот шаблон. Остальные
                шаблоны и их задачи сохранятся.
              </p>
            </>
          )}
        </FormDialog>
      )}
      {dialog?.kind === "task" && dialog.from && (
        <CopyDialog
          task={dialog.task ?? emptyTask}
          schedules={catalog?.schedules ?? []}
          initial={selected}
          onClose={close}
          save={(id, task) => mutate({ op: "save_task", schedule: id, task })}
        />
      )}
      {dialog?.kind === "task" && !dialog.from && (
        <TaskForm
          task={
            dialog.task ?? {
              ...emptyTask,
              weekdays: schedule?.weekdays.length ? schedule.weekdays : allDays,
            }
          }
          categories={catalog?.categories ?? []}
          onClose={close}
          save={(task) => mutate({ op: "save_task", schedule: selected, task })}
        />
      )}
      {dialog?.kind === "category" && (
        <FormDialog
          title={
            dialog.category ? "Редактировать категорию" : "Новая категория"
          }
          onClose={close}
          save={(values) =>
            mutate({
              op: "save_category",
              category: {
                id: dialog.category?.id ?? "",
                name: field(values, "name"),
                color: field(values, "color"),
                icon: field(values, "icon"),
              },
            })
          }
        >
          <label>
            Название
            <input
              name="name"
              required
              maxLength={400}
              defaultValue={dialog.category?.name ?? ""}
            />
          </label>
          <div className="planner-fields">
            <label>
              Цвет
              <input
                name="color"
                type="color"
                defaultValue={dialog.category?.color ?? "#9365dd"}
              />
            </label>
            <label>
              Значок
              <select
                name="icon"
                defaultValue={dialog.category?.icon ?? "calendar"}
              >
                {Object.entries(symbols).map(([v, item]) => (
                  <option key={v} value={v}>
                    {item[1]}
                  </option>
                ))}
                {dialog.category && !symbols[dialog.category.icon] && (
                  <option value={dialog.category.icon}>
                    {dialog.category.icon}
                  </option>
                )}
              </select>
            </label>
          </div>
        </FormDialog>
      )}
      {dialog?.kind === "delete" && (
        <FormDialog
          title="Подтвердить удаление"
          onClose={close}
          submit="Удалить"
          save={() => mutate(dialog.op)}
        >
          <p>Удалить «{dialog.label}» из конструктора?</p>
        </FormDialog>
      )}
      {dialog?.kind === "remove-category" && (
        <FormDialog
          title="Удалить категорию"
          onClose={close}
          submit="Удалить"
          save={(values) =>
            mutate({
              op: "delete_category",
              id: dialog.category.id,
              replacement: optional(field(values, "replacement")),
            })
          }
        >
          <p>Задачи категории «{dialog.category.name}» сохранятся.</p>
          <label>
            Новая категория для задач
            <select name="replacement">
              <option value="">Без категории</option>
              {catalog?.categories
                .filter((c) => c.id !== dialog.category.id)
                .map((c) => (
                  <option key={c.id} value={c.id}>
                    {c.name}
                  </option>
                ))}
            </select>
          </label>
        </FormDialog>
      )}
    </>
  );
}

function CopyDialog({
  task,
  schedules,
  initial,
  onClose,
  save,
}: {
  task: Task;
  schedules: Schedule[];
  initial: string;
  onClose: () => void;
  save: (id: string, task: Task) => Promise<unknown>;
}) {
  return (
    <FormDialog
      title="Дублировать задачу"
      onClose={onClose}
      submit="Дублировать"
      save={(values) => {
        const id = field(values, "schedule");
        const destination = schedules.find((s) => s.id === id);
        return save(id, {
          ...task,
          title: field(values, "title"),
          weekdays:
            destination?.weekdays.length && id !== initial && !task.once_on
              ? destination.weekdays
              : task.weekdays,
          parallel: values.has("parallel"),
        });
      }}
    >
      <label>
        Название
        <input name="title" defaultValue={task.title} required />
      </label>
      <label>
        Целевой шаблон
        <select name="schedule" defaultValue={initial}>
          {schedules.map((s) => (
            <option key={s.id} value={s.id}>
              {s.name}
            </option>
          ))}
        </select>
      </label>
      <label className="planner-check">
        <input name="parallel" type="checkbox" defaultChecked={task.parallel} />
        Разрешить пересечения
      </label>
    </FormDialog>
  );
}

const symbols: Record<string, [string, string]> = {
  calendar: ["▣", "Календарь"],
  book: ["▤", "Книга"],
  heart: ["♡", "Здоровье"],
  star: ["✦", "Звезда"],
  moon: ["☾", "Луна"],
  briefcase: ["▦", "Работа"],
};
export function TaskSymbol({
  color,
  icon,
}: {
  color?: string | null;
  icon?: string | null;
}) {
  return (
    <span
      className="planner-symbol"
      aria-hidden="true"
      style={{ color: color ?? undefined }}
    >
      {(icon && symbols[icon]?.[0]) || "•"}
    </span>
  );
}
