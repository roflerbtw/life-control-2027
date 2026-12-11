import { useEffect, useState } from "react";
import { Button, Modal } from "../components";
import { FormDialog, field } from "../planner/forms";
import { historyChange, historyDay, longDate, pending } from "./model";
import type { HistoryDay } from "./model";

export default function CloseDay({
  date,
  initial,
  onClose,
  onSaved,
}: {
  date: string;
  initial?: HistoryDay;
  onClose: () => void;
  onSaved: () => void;
}) {
  const [day, setDay] = useState(initial);
  const [error, setError] = useState("");
  useEffect(() => {
    if (initial) return;
    let active = true;
    void historyDay(date)
      .then((value) => {
        if (!active) return;
        if (value) setDay(value);
        else setError("Сначала создайте запись дня или добавьте задачу.");
      })
      .catch((e) => {
        if (active) setError(String(e));
      });
    return () => {
      active = false;
    };
  }, [date, initial]);

  if (!day)
    return (
      <Modal title="Завершить день" onClose={onClose}>
        {error ? (
          <p role="alert">{error}</p>
        ) : (
          <p role="status">Загружаем задачи и цели…</p>
        )}
        {error === "Сначала создайте запись дня или добавьте задачу." && (
          <Button
            variant="primary"
            onClick={() => {
              void historyChange({ op: "prepare", date, from_template: false })
                .then(() => historyDay(date))
                .then((value) => {
                  if (value) setDay(value);
                })
                .catch((e) => setError(String(e)));
            }}
          >
            Создать запись дня
          </Button>
        )}
        <Button onClick={onClose}>Закрыть</Button>
      </Modal>
    );
  if (day.state === "closed")
    return (
      <Modal title="День уже завершён" onClose={onClose}>
        <Button
          onClick={() => {
            onClose();
            onSaved();
          }}
        >
          Открыть итог
        </Button>
      </Modal>
    );
  const open = day.tasks.filter(pending);
  const goals = new Map(day.goals.map((goal) => [goal.task_id, goal]));
  return (
    <FormDialog
      title="Завершить день"
      wide
      submit="Сохранить итог"
      cancel={open.length ? "Вернуться к задачам" : "Отмена"}
      onClose={onClose}
      save={async (values) => {
        const outcomes = open.flatMap((task) => {
          const status = field(values, "status-" + task.id);
          return status
            ? [
                {
                  id: task.id,
                  revision: task.revision,
                  status,
                  reason: field(values, "reason-" + task.id),
                },
              ]
            : [];
        });
        await historyChange({
          op: "close",
          date,
          revision: day.revision,
          notes: field(values, "notes"),
          target: Number(field(values, "target")),
          remember_target: values.has("remember-target"),
          outcomes,
        });
        onSaved();
      }}
    >
      <p>{longDate(date)}</p>
      <p className="muted">
        {open.length
          ? "Проверьте незавершённые задачи и цели. Можно вернуться к выполнению, оставить 0 баллов или указать исход и причину."
          : "Все задачи и цели получили статус. Добавьте заметку и сохраните итог."}
      </p>
      {open.length > 0 && (
        <div className="history-close-list">
          {open.map((task) => {
            const goal = goals.get(task.id);
            return (
              <fieldset className="planner-details" key={task.id}>
                <legend>{task.title}</legend>
                <p className="muted">
                  {goal
                    ? task.required
                      ? "Обязательная цель"
                      : "Необязательная цель"
                    : task.required
                      ? "Обязательная задача"
                      : "Необязательная задача"}
                </p>
                <OutcomeFields id={task.id} required={task.required} />
              </fieldset>
            );
          })}
        </div>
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
          defaultValue={day.default_target}
        />
      </label>
      <label className="planner-check">
        <input name="remember-target" type="checkbox" />
        Использовать этот порог для следующих дней
      </label>
      <label>
        Заметка дня
        <textarea name="notes" rows={3} defaultValue={day.notes} />
      </label>
    </FormDialog>
  );
}

function OutcomeFields({ id, required }: { id: string; required: boolean }) {
  const [status, setStatus] = useState("");
  return (
    <div className="planner-fields">
      <label>
        Исход
        <select
          name={"status-" + id}
          value={status}
          onChange={(e) => setStatus(e.target.value)}
        >
          <option value="">
            {required
              ? "Оставить незавершённым · 0 баллов"
              : "Оставить незавершённым"}
          </option>
          <option value="missed">Отметить пропуск</option>
          <option value="excused">Уважительная отмена</option>
        </select>
      </label>
      {status && (
        <label>
          Причина
          <input
            name={"reason-" + id}
            required={required || status === "excused"}
            maxLength={600}
          />
        </label>
      )}
    </div>
  );
}
