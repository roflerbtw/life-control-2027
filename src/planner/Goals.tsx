import { useEffect, useState } from "react";
import { Plus, Target } from "lucide-react";
import { Button, Empty, PageHeader, Panel } from "../components";
import { FormDialog, GoalForm, numberField } from "./forms";
import { change, kindNames, loadCatalog, weekdays } from "./model";
import type { Catalog, Goal } from "./model";

export default function Goals({ onToday }: { onToday: () => void }) {
  const [catalog, setCatalog] = useState<Catalog>();
  const [editing, setEditing] = useState<Goal | true | null>(null);
  const [removing, setRemoving] = useState<Goal>();
  const [rules, setRules] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    let active = true;
    void loadCatalog()
      .then((value) => {
        if (active) setCatalog(value);
      })
      .catch((e) => {
        if (active) setError(String(e));
      });
    return () => {
      active = false;
    };
  }, []);
  async function mutate(command: Record<string, unknown>) {
    await change(command);
    setCatalog(await loadCatalog());
  }
  return (
    <>
      <PageHeader
        eyebrow="ЛИЧНОЕ РАЗВИТИЕ"
        title="Привычки и цели"
        description="Создавайте цели и отмечайте результаты в разделе «Мой день»."
        action={
          <Button
            variant="primary"
            icon={Plus}
            data-guide-target="goals"
            onClick={() => setEditing(true)}
          >
            Добавить цель
          </Button>
        }
      />
      {error && (
        <p className="error-inline" role="alert">
          {error}
        </p>
      )}
      <Panel
        title="Ваши цели"
        action={<Button onClick={onToday}>Открыть мой день</Button>}
      >
        {catalog?.goals.length ? (
          <ul className="planner-flat">
            {catalog.goals.map((goal) => (
              <li key={goal.id} className="planner-item">
                <div className="planner-item-main">
                  <strong>{goal.title}</strong>
                  <p className="muted">
                    {[
                      kindNames[goal.kind],
                      goal.required ? "Обязательная" : "Необязательная",
                      goal.config.once_on ??
                        goal.config.weekdays
                          ?.map((d) => weekdays[d - 1])
                          .join(", "),
                      goal.config.deadline ? "До " + goal.config.deadline : "",
                    ]
                      .filter(Boolean)
                      .join(" · ")}
                  </p>
                  <div className="planner-actions">
                    <Button onClick={() => setEditing(goal)}>Изменить</Button>
                    <Button variant="ghost" onClick={() => setRemoving(goal)}>
                      Архивировать
                    </Button>
                  </div>
                </div>
              </li>
            ))}
          </ul>
        ) : (
          <Empty
            compact
            icon={Target}
            title="Список целей пуст"
            description="Добавьте привычку, измеримую цель, длительность или набор подзадач."
          />
        )}
      </Panel>
      {catalog && (
        <Panel
          title="Правила дисциплины"
          action={<Button onClick={() => setRules(true)}>Настроить</Button>}
        >
          <p>
            {catalog.rules.on_time}% вовремя · {catalog.rules.late}% с
            опозданием · {catalog.rules.missed}% за пропуск
          </p>
          <p className="muted">
            Допустимое опоздание {catalog.rules.grace_minutes} мин. Новые
            правила применяются к будущим дням.
          </p>
        </Panel>
      )}
      {editing && (
        <GoalForm
          goal={editing === true ? undefined : editing}
          onClose={() => setEditing(null)}
          save={(goal) => mutate({ op: "save_goal", goal })}
        />
      )}
      {removing && (
        <FormDialog
          title="Архивировать цель"
          onClose={() => setRemoving(undefined)}
          submit="Архивировать"
          save={() => mutate({ op: "archive_goal", id: removing.id })}
        >
          <p>Убрать «{removing.title}» из будущих расписаний?</p>
        </FormDialog>
      )}
      {rules && catalog && (
        <FormDialog
          title="Правила дисциплины"
          onClose={() => setRules(false)}
          save={(values) =>
            mutate({
              op: "save_rules",
              rules: {
                on_time: numberField(values, "on_time"),
                late: numberField(values, "late"),
                missed: numberField(values, "missed"),
                grace_minutes: numberField(values, "grace_minutes"),
              },
            })
          }
        >
          <div className="planner-fields">
            <label>
              Вовремя, %
              <input
                type="number"
                name="on_time"
                min={0}
                max={100}
                step="any"
                required
                defaultValue={catalog.rules.on_time}
              />
            </label>
            <label>
              С опозданием, %
              <input
                type="number"
                name="late"
                min={0}
                max={100}
                step="any"
                required
                defaultValue={catalog.rules.late}
              />
            </label>
            <label>
              Пропуск, %
              <input
                type="number"
                name="missed"
                min={0}
                max={100}
                step="any"
                required
                defaultValue={catalog.rules.missed}
              />
            </label>
            <label>
              Допустимое опоздание, мин
              <input
                type="number"
                name="grace_minutes"
                min={0}
                max={1440}
                required
                defaultValue={catalog.rules.grace_minutes}
              />
            </label>
          </div>
        </FormDialog>
      )}
    </>
  );
}
