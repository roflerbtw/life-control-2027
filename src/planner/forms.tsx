import { useState } from "react";
import type { FormEvent, ReactNode } from "react";
import { Button, Modal } from "../components";
import { allDays, emptyTask, kindNames, optional, weekdays } from "./model";
import type { Category, Goal, Kind, Part, Task } from "./model";

export function FormDialog({
  title,
  children,
  onClose,
  save,
  submit = "Сохранить",
  cancel = "Отмена",
  wide,
}: {
  title: string;
  children: ReactNode;
  onClose: () => void;
  save: (values: FormData) => Promise<unknown>;
  submit?: string;
  cancel?: string;
  wide?: boolean;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  function onSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy) return;
    const values = new FormData(event.currentTarget);
    setBusy(true);
    setError("");
    void Promise.resolve()
      .then(() => save(values))
      .then(onClose)
      .catch((cause) => setError(String(cause)))
      .finally(() => setBusy(false));
  }
  return (
    <Modal
      title={title}
      onClose={() => {
        if (!busy) onClose();
      }}
      wide={wide}
    >
      <form className="planner-form" onSubmit={onSubmit}>
        {children}
        {error && (
          <p className="error-inline" role="alert">
            {error}
          </p>
        )}
        <div className="modal-footer">
          <Button type="button" disabled={busy} onClick={onClose}>
            {cancel}
          </Button>
          <Button type="submit" variant="primary" disabled={busy}>
            {busy ? "Сохраняем…" : submit}
          </Button>
        </div>
      </form>
    </Modal>
  );
}
export const field = (form: FormData, key: string) =>
  String(form.get(key) ?? "").trim();
export const numberField = (form: FormData, key: string) =>
  field(form, key) ? Number(field(form, key)) : null;
export const checked = (form: FormData, key: string) => form.has(key);
export function Weekdays({
  initial,
  legend = "Дни недели",
}: {
  initial: number[];
  legend?: string;
}) {
  return (
    <fieldset className="planner-days">
      <legend>{legend}</legend>
      {weekdays.map((day, i) => (
        <label key={day}>
          <input
            type="checkbox"
            name="weekday"
            value={i + 1}
            defaultChecked={initial.includes(i + 1)}
          />
          {day}
        </label>
      ))}
    </fieldset>
  );
}
export const selectedDays = (form: FormData) =>
  form.getAll("weekday").map(Number);
function lines(input: string) {
  return input
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean);
}

export function TaskForm({
  task = emptyTask,
  today,
  categories,
  onClose,
  save,
}: {
  task?: Task;
  today?: string;
  categories: Category[];
  onClose: () => void;
  save: (task: Task) => Promise<unknown>;
}) {
  const [timing, setTiming] = useState(
    task.point_event ? "point" : task.start ? "interval" : "flex",
  );
  const [once, setOnce] = useState(Boolean(task.once_on));
  return (
    <FormDialog
      title={task.id ? "Редактировать задачу" : "Новая задача"}
      onClose={onClose}
      wide
      save={(form) => {
        const get = (key: string) => field(form, key);
        const start = timing === "flex" ? null : optional(get("start"));
        let end =
          timing === "point"
            ? start
            : timing === "interval"
              ? optional(get("end"))
              : null;
        let offset =
          timing === "interval" && checked(form, "overnight") ? 1 : 0;
        const duration = numberField(form, "duration");
        if (timing === "interval" && start && !end && duration) {
          const [hour, minute] = start.split(":").map(Number);
          const total = hour * 60 + minute + duration;
          offset = Math.floor(total / 1440);
          end = [Math.floor((total % 1440) / 60), total % 60]
            .map((n) => String(n).padStart(2, "0"))
            .join(":");
        }
        if (timing === "interval" && !end)
          throw Error("Укажи окончание или длительность интервала.");
        return save({
          ...task,
          title: get("title"),
          description: get("description"),
          category: optional(get("category")),
          required: checked(form, "required"),
          start,
          end,
          duration_minutes: timing === "flex" ? duration : null,
          end_day_offset: offset,
          point_event: timing === "point",
          wake_day: timing === "interval" && checked(form, "wake"),
          weekdays: today || once ? allDays : selectedDays(form),
          once_on: today ?? (once ? optional(get("once")) : null),
          active_from: today || once ? null : optional(get("from")),
          active_until: today || once ? null : optional(get("until")),
          parallel: checked(form, "parallel"),
          grace_minutes: numberField(form, "grace"),
          subtasks: lines(get("subtasks")),
          reminders: get("reminders")
            .split(",")
            .map((s) => s.trim())
            .filter(Boolean)
            .map(Number),
          color: optional(get("color")),
          icon: optional(get("icon")),
          comment: optional(get("comment")),
          fold: optional(get("fold")),
        });
      }}
    >
      <label>
        Название
        <input
          name="title"
          required
          maxLength={400}
          defaultValue={task.title}
        />
      </label>
      <label>
        Описание
        <textarea name="description" rows={2} defaultValue={task.description} />
      </label>
      <div className="planner-fields">
        <label>
          Категория
          <select name="category" defaultValue={task.category ?? ""}>
            <option value="">Без категории</option>
            {categories.map((c) => (
              <option key={c.id} value={c.id}>
                {c.name}
              </option>
            ))}
          </select>
        </label>
        <label>
          Время
          <select value={timing} onChange={(e) => setTiming(e.target.value)}>
            <option value="flex">Без фиксированного времени</option>
            <option value="point">Точное время</option>
            <option value="interval">Интервал</option>
          </select>
        </label>
        {timing !== "flex" && (
          <label>
            Начало
            <input
              name="start"
              type="time"
              step={60}
              required
              defaultValue={task.start ?? ""}
            />
          </label>
        )}
        {timing === "interval" && (
          <label>
            Окончание
            <input
              name="end"
              type="time"
              step={60}
              defaultValue={task.end ?? ""}
            />
          </label>
        )}
        {timing !== "point" && (
          <label>
            Продолжительность, мин
            <input
              name="duration"
              type="number"
              min={1}
              max={1439}
              defaultValue={task.duration_minutes ?? ""}
            />
          </label>
        )}
        <label>
          Допустимое опоздание, мин
          <input
            name="grace"
            type="number"
            min={0}
            max={1440}
            defaultValue={task.grace_minutes ?? ""}
            placeholder="По общему правилу"
          />
        </label>
      </div>
      {timing === "interval" && (
        <div className="planner-actions">
          <label className="planner-check">
            <input
              name="overnight"
              type="checkbox"
              defaultChecked={task.end_day_offset > 0}
            />
            Окончание на следующий день
          </label>
          <label className="planner-check">
            <input name="wake" type="checkbox" defaultChecked={task.wake_day} />
            Сон относится к дню пробуждения
          </label>
        </div>
      )}
      <div className="planner-actions">
        <label className="planner-check">
          <input
            name="required"
            type="checkbox"
            defaultChecked={task.required}
          />
          Обязательная
        </label>
        <label className="planner-check">
          <input
            name="parallel"
            type="checkbox"
            defaultChecked={task.parallel}
          />
          Разрешить пересечения
        </label>
      </div>
      {!today && (
        <>
          <label className="planner-check">
            <input
              type="checkbox"
              checked={once}
              onChange={(e) => setOnce(e.target.checked)}
            />
            Разовая задача
          </label>
          {once ? (
            <label>
              Дата
              <input
                name="once"
                type="date"
                required
                defaultValue={task.once_on ?? ""}
              />
            </label>
          ) : (
            <>
              <Weekdays initial={task.weekdays} />
              <div className="planner-fields">
                <label>
                  Повторять с
                  <input
                    name="from"
                    type="date"
                    defaultValue={task.active_from ?? ""}
                  />
                </label>
                <label>
                  Повторять по
                  <input
                    name="until"
                    type="date"
                    defaultValue={task.active_until ?? ""}
                  />
                </label>
              </div>
            </>
          )}
        </>
      )}
      <details className="planner-details">
        <summary>Оформление, подзадачи и напоминания</summary>
        <div className="planner-fields">
          <label>
            Цвет (#RRGGBB)
            <input
              name="color"
              defaultValue={task.color ?? ""}
              pattern="#[0-9A-Fa-f]{6}"
              placeholder="Цвет категории"
            />
          </label>
          <label>
            Значок
            <select name="icon" defaultValue={task.icon ?? ""}>
              <option value="">Значок категории</option>
              <option value="calendar">Календарь</option>
              <option value="book">Книга</option>
              <option value="heart">Здоровье</option>
              <option value="star">Звезда</option>
              <option value="moon">Луна</option>
              <option value="briefcase">Работа</option>
              {task.icon &&
                ![
                  "calendar",
                  "book",
                  "heart",
                  "star",
                  "moon",
                  "briefcase",
                ].includes(task.icon) && (
                  <option value={task.icon}>{task.icon}</option>
                )}
            </select>
          </label>
          <label>
            При переводе часов
            <select name="fold" defaultValue={task.fold ?? ""}>
              <option value="">Запросить уточнение</option>
              <option value="earlier">Раннее время</option>
              <option value="later">Позднее время</option>
            </select>
          </label>
          <label>
            Напоминания, минут до начала
            <input
              name="reminders"
              defaultValue={task.reminders.join(", ")}
              placeholder="Например, 5, 15"
            />
          </label>
        </div>
        <p className="muted">
          Системная доставка напоминаний запланирована на P7.
        </p>
        <label>
          Подзадачи, по одной на строку
          <textarea
            name="subtasks"
            rows={3}
            defaultValue={task.subtasks.join("\n")}
          />
        </label>
        <label>
          Комментарий
          <textarea name="comment" rows={2} defaultValue={task.comment ?? ""} />
        </label>
      </details>
    </FormDialog>
  );
}

export function GoalForm({
  goal,
  onClose,
  save,
}: {
  goal?: Goal;
  onClose: () => void;
  save: (goal: Goal) => Promise<unknown>;
}) {
  const [kind, setKind] = useState<Kind>(goal?.kind ?? "check");
  const [once, setOnce] = useState(Boolean(goal?.config.once_on));
  const [parts, setParts] = useState<(Part & { key: number })[]>(() =>
    (goal?.config.parts ?? []).map((part, key) => ({ ...part, key })),
  );
  const [nextKey, setNextKey] = useState(parts.length);
  const [setsMode, setSetsMode] = useState(
    Boolean(goal?.config.sets && goal?.config.reps && !goal?.config.parts),
  );
  return (
    <FormDialog
      title={goal ? "Редактировать цель" : "Новая цель или привычка"}
      onClose={onClose}
      wide
      save={(form) => {
        const target = numberField(form, "target");
        const config: Goal["config"] = {
          ...goal?.config,
          weekdays: once ? [] : selectedDays(form),
          once_on: once ? optional(field(form, "date")) : null,
          active_from: once ? null : optional(field(form, "from")),
          active_until: once ? null : optional(field(form, "until")),
          deadline: optional(field(form, "deadline")),
        };
        if (kind === "composite" && setsMode) {
          config.sets = Number(field(form, "sets"));
          config.reps = Number(field(form, "reps"));
          delete config.parts;
        } else if (kind === "composite") {
          const titles = form.getAll("part-title");
          config.parts = form.getAll("part-target").map((value, i) => ({
            title: String(titles[i]).trim(),
            target: Number(value),
          }));
        } else delete config.parts;
        return save({
          id: goal?.id ?? "",
          title: field(form, "title"),
          kind,
          required: checked(form, "required"),
          target:
            kind === "duration" && target !== null
              ? Math.round(target * 60)
              : target,
          unit: kind === "quantity" ? optional(field(form, "unit")) : null,
          config,
        });
      }}
    >
      <label>
        Название
        <input
          name="title"
          required
          maxLength={400}
          defaultValue={goal?.title ?? ""}
        />
      </label>
      <div className="planner-fields">
        <label>
          Тип
          <select
            value={kind}
            onChange={(e) => setKind(e.target.value as Kind)}
          >
            {Object.entries(kindNames).map(([v, name]) => (
              <option key={v} value={v}>
                {name}
              </option>
            ))}
          </select>
        </label>
        {(kind === "quantity" || kind === "duration") && (
          <label key={kind}>
            {kind === "duration" ? "Цель, мин" : "Целевое количество"}
            <input
              name="target"
              type="number"
              min="0.01"
              step="any"
              required
              defaultValue={
                goal?.kind === kind && goal.target !== null
                  ? goal.target / (kind === "duration" ? 60 : 1)
                  : ""
              }
            />
          </label>
        )}
        {kind === "quantity" && (
          <label>
            Единица измерения
            <input name="unit" maxLength={80} defaultValue={goal?.unit ?? ""} />
          </label>
        )}
        <label>
          Срок выполнения
          <input
            name="deadline"
            type="time"
            step={60}
            defaultValue={goal?.config.deadline ?? ""}
          />
        </label>
      </div>
      {kind === "composite" && (
        <div className="planner-details">
          <label className="planner-check">
            <input
              type="checkbox"
              checked={setsMode}
              onChange={(e) => setSetsMode(e.target.checked)}
            />
            Подходы и повторения
          </label>
          {setsMode ? (
            <div className="planner-fields">
              <label>
                Подходы
                <input
                  name="sets"
                  type="number"
                  min={1}
                  max={100}
                  required
                  defaultValue={goal?.config.sets ?? 1}
                />
              </label>
              <label>
                Повторения в подходе
                <input
                  name="reps"
                  type="number"
                  min={1}
                  required
                  defaultValue={goal?.config.reps ?? ""}
                />
              </label>
            </div>
          ) : (
            <>
              {parts.map((part, i) => (
                <div className="planner-fields" key={part.key}>
                  <label>
                    Подзадача {i + 1}
                    <input
                      name="part-title"
                      required
                      defaultValue={part.title}
                    />
                  </label>
                  <label>
                    Целевое значение
                    <input
                      name="part-target"
                      type="number"
                      min="0.01"
                      step="any"
                      required
                      defaultValue={part.target}
                    />
                  </label>
                  <Button
                    type="button"
                    onClick={() =>
                      setParts((current) =>
                        current.filter((entry) => entry.key !== part.key),
                      )
                    }
                  >
                    Убрать
                  </Button>
                </div>
              ))}
              <Button
                type="button"
                onClick={() => {
                  setParts([...parts, { key: nextKey, title: "", target: 1 }]);
                  setNextKey(nextKey + 1);
                }}
              >
                Добавить часть цели
              </Button>
            </>
          )}
        </div>
      )}
      <div className="planner-actions">
        <label className="planner-check">
          <input
            name="required"
            type="checkbox"
            defaultChecked={goal?.required ?? true}
          />
          Обязательная
        </label>
        <label className="planner-check">
          <input
            type="checkbox"
            checked={once}
            onChange={(e) => setOnce(e.target.checked)}
          />
          Разовая цель
        </label>
      </div>
      {once ? (
        <label>
          Дата
          <input
            name="date"
            type="date"
            required
            defaultValue={goal?.config.once_on ?? ""}
          />
        </label>
      ) : (
        <>
          <Weekdays
            initial={
              goal?.config.weekdays?.length ? goal.config.weekdays : allDays
            }
          />
          <div className="planner-fields">
            <label>
              Повторять с
              <input
                name="from"
                type="date"
                defaultValue={goal?.config.active_from ?? ""}
              />
            </label>
            <label>
              Повторять по
              <input
                name="until"
                type="date"
                defaultValue={goal?.config.active_until ?? ""}
              />
            </label>
          </div>
        </>
      )}
    </FormDialog>
  );
}
