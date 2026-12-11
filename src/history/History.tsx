import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { KeyboardEvent } from "react";
import { CalendarDays, ChevronLeft, ChevronRight } from "lucide-react";
import { Button, Empty, PageHeader, Panel } from "../components";
import { FormDialog, checked } from "../planner/forms";
import { weekdays } from "../planner/model";
import DayDetails from "./DayDetails";
import {
  historyChange,
  historyDay,
  loadMonth,
  longDate,
  percent,
} from "./model";
import type { CalendarDay, HistoryDay } from "./model";

const yearMonth = (date: string) => date.slice(0, 7);
function calendarDate(iso: string) {
  return new Date(iso + "T12:00Z");
}
function asISO(date: Date) {
  return date.toISOString().slice(0, 10);
}
function moveMonths(month: string, offset: number) {
  const date = calendarDate(month + "-01");
  date.setUTCMonth(date.getUTCMonth() + offset);
  return date.getUTCFullYear() >= 1 ? yearMonth(asISO(date)) : month;
}
function marker(day?: CalendarDay) {
  if (!day) return { style: "empty", label: "Данных нет", symbol: "—" };
  if (day.state === "open")
    return { style: "open", label: "Незавершён", symbol: "○" };
  if (day.score === null || day.target === null)
    return {
      style: "closed",
      label: "Завершён",
      symbol: day.score === null ? "✓" : percent(day.score),
    };
  return day.score >= day.target
    ? {
        style: "met",
        label: "Цель достигнута",
        symbol: "✓ " + percent(day.score),
      }
    : { style: "below", label: "Ниже цели", symbol: "↓ " + percent(day.score) };
}
const legend = [
  ["met", "✓ Цель достигнута"],
  ["below", "↓ Ниже цели"],
  ["open", "○ Незавершён"],
  ["closed", "✓ Завершён"],
  ["empty", "— Данных нет"],
];

export default function History({
  today,
  revision,
  onToday,
}: {
  today: string;
  revision: number;
  onToday: () => void;
}) {
  const [selected, setSelected] = useState(today);
  const [month, setMonth] = useState(yearMonth(today));
  const [loaded, setLoaded] = useState<{
    month: string;
    days: CalendarDay[];
  }>();
  const [detail, setDetail] = useState<{
    date: string;
    day: HistoryDay | null;
  }>();
  const [refresh, setRefresh] = useState(0);
  const [prepare, setPrepare] = useState(false);
  const [monthError, setMonthError] = useState("");
  const [dayError, setDayError] = useState("");
  const focusDay = useRef(false);
  const grid = useRef<HTMLDivElement>(null);
  const first = calendarDate(month + "-01");
  const leading = (first.getUTCDay() + 6) % 7;
  const last = calendarDate(moveMonths(month, 1) + "-01");
  last.setUTCDate(0);
  const dayCount = last.getUTCDate();
  const days = useMemo(
    () =>
      new Map(
        loaded?.month === month
          ? loaded.days.map((row) => [row.date, row])
          : [],
      ),
    [loaded, month],
  );
  function choose(date: string) {
    if (!/^\d{4}-\d{2}-\d{2}$/.test(date) || date > today) return;
    setDayError("");
    setSelected(date);
    setMonth(yearMonth(date));
  }
  function chooseMonth(value: string) {
    if (
      !/^\d{4}-\d{2}$/.test(value) ||
      value > yearMonth(today) ||
      value.slice(0, 4) === "0000"
    )
      return;
    choose(value === yearMonth(today) ? today : value + "-01");
  }
  useEffect(() => {
    let active = true;
    const [year, value] = month.split("-").map(Number);
    void loadMonth(year, value)
      .then((entries) => {
        if (active) {
          setLoaded({ month, days: entries });
          setMonthError("");
        }
      })
      .catch((e) => {
        if (active) setMonthError(String(e));
      });
    return () => {
      active = false;
    };
  }, [month, today, revision, refresh]);
  useEffect(() => {
    let active = true;
    void historyDay(selected)
      .then((day) => {
        if (active) setDetail({ date: selected, day });
      })
      .catch((e) => {
        if (active) setDayError(String(e));
      });
    return () => {
      active = false;
    };
  }, [selected, today, revision, refresh]);
  useLayoutEffect(() => {
    if (!focusDay.current) return;
    focusDay.current = false;
    grid.current
      ?.querySelector<HTMLButtonElement>('[aria-pressed="true"]')
      ?.focus();
  }, [selected]);
  function keyboard(event: KeyboardEvent<HTMLButtonElement>, date: string) {
    const offsets: Record<string, number> = {
      ArrowLeft: -1,
      ArrowRight: 1,
      ArrowUp: -7,
      ArrowDown: 7,
    };
    const offset = offsets[event.key];
    if (!offset) return;
    event.preventDefault();
    const candidate = calendarDate(date);
    candidate.setUTCDate(candidate.getUTCDate() + offset);
    if (candidate.getUTCFullYear() < 1 || candidate.getUTCFullYear() > 9999)
      return;
    const target = asISO(candidate);
    if (target > today || target === selected) return;
    focusDay.current = true;
    choose(target);
  }
  const show = detail?.date === selected ? detail : null;
  const dirty = () => setRefresh((old) => old + 1);
  return (
    <>
      <PageHeader
        eyebrow="ВАША ИСТОРИЯ"
        title="История"
        description="Откройте нужную дату, чтобы просмотреть распорядок и итог дня."
        action={
          <Button icon={CalendarDays} onClick={() => choose(today)}>
            Сегодня
          </Button>
        }
      />
      <div className="history-grid history-layout">
        <Panel className="calendar-panel history-calendar">
          <div className="calendar-title">
            <button
              type="button"
              className="icon-button"
              aria-label="Предыдущий месяц"
              disabled={month === "0001-01"}
              onClick={() => chooseMonth(moveMonths(month, -1))}
            >
              <ChevronLeft size={20} />
            </button>
            <h2>
              {first.toLocaleDateString("ru-RU", {
                month: "long",
                year: "numeric",
                timeZone: "UTC",
              })}
            </h2>
            <button
              type="button"
              className="icon-button"
              aria-label="Следующий месяц"
              disabled={month >= yearMonth(today)}
              onClick={() => chooseMonth(moveMonths(month, 1))}
            >
              <ChevronRight size={20} />
            </button>
          </div>
          <div className="history-pickers">
            <label>
              Месяц и год
              <input
                aria-label="Месяц и год"
                type="month"
                min="0001-01"
                max={yearMonth(today)}
                value={month}
                onChange={(e) => chooseMonth(e.target.value)}
              />
            </label>
            <label>
              Перейти к дате
              <input
                aria-label="Перейти к дате"
                type="date"
                min="0001-01-01"
                max={today}
                value={selected}
                onChange={(e) => choose(e.target.value)}
              />
            </label>
          </div>
          {monthError && (
            <p className="error-inline" role="alert">
              {monthError}
            </p>
          )}
          <div
            ref={grid}
            className="calendar-grid"
            role="group"
            aria-label="Дни выбранного месяца"
            aria-busy={loaded?.month !== month}
          >
            {weekdays.map((day) => (
              <span className="weekday-name" key={day}>
                {day}
              </span>
            ))}
            {Array.from({ length: leading }, (_, i) => (
              <span aria-hidden="true" key={"gap-" + i} />
            ))}
            {Array.from({ length: dayCount }, (_, index) => {
              const date = month + "-" + String(index + 1).padStart(2, "0");
              const identity = marker(days.get(date));
              const accessible = [
                longDate(date),
                date === today ? "сегодня" : "",
                date > today ? "будущий день" : identity.label,
                days.get(date)?.score != null
                  ? percent(days.get(date)!.score)
                  : "",
              ]
                .filter(Boolean)
                .join(", ");
              return (
                <button
                  key={date}
                  type="button"
                  className={date === selected ? "selected" : ""}
                  data-day={date}
                  data-state={identity.style}
                  aria-label={accessible}
                  aria-pressed={date === selected}
                  aria-current={date === today ? "date" : undefined}
                  disabled={date > today}
                  tabIndex={date === selected ? 0 : -1}
                  onClick={() => choose(date)}
                  onKeyDown={(e) => keyboard(e, date)}
                >
                  <span>{index + 1}</span>
                  <small aria-hidden="true">
                    {date <= today ? identity.symbol : ""}
                  </small>
                </button>
              );
            })}
          </div>
          <ul className="history-legend" aria-label="Обозначения календаря">
            {legend.map(([kind, label]) => (
              <li data-state={kind} key={kind}>
                {label}
              </li>
            ))}
          </ul>
        </Panel>
        <div className="history-day-column">
          {dayError && (
            <p className="error-inline" role="alert">
              {dayError}
            </p>
          )}
          {show?.day ? (
            <DayDetails
              key={selected}
              day={show.day}
              today={today}
              onToday={onToday}
              onSaved={dirty}
            />
          ) : (
            <Panel title={longDate(selected)}>
              {show ? (
                <Empty
                  compact
                  icon={CalendarDays}
                  title="Данных нет"
                  description="Вы можете начать запись с пустого дня или взять план из текущего шаблона."
                  action={
                    <div className="planner-actions">
                      <Button
                        variant="primary"
                        onClick={() => setPrepare(true)}
                      >
                        Заполнить день
                      </Button>
                      {today === selected && (
                        <Button onClick={onToday}>Открыть мой день</Button>
                      )}
                    </div>
                  }
                />
              ) : (
                !dayError && <p role="status">Загружаем запись…</p>
              )}
            </Panel>
          )}
        </div>
      </div>
      {prepare && (
        <FormDialog
          title="Создать запись дня"
          onClose={() => setPrepare(false)}
          submit="Открыть день"
          save={async (values) => {
            await historyChange({
              op: "prepare",
              date: selected,
              from_template: checked(values, "template"),
            });
            dirty();
          }}
        >
          <p>{longDate(selected)}</p>
          <label className="planner-check">
            <input name="template" type="checkbox" />
            Взять план из текущего шаблона недели
          </label>
          <p className="muted">
            Если включить шаблон, будут сохранены только плановые задачи и цели.
            Факты вводятся вручную.
          </p>
        </FormDialog>
      )}
    </>
  );
}
