import { useState } from "react";
import { percent } from "../history/model";
import { formatRange, formatDay, formatNumber } from "./model";
import type { Bucket, DayPoint } from "./model";

type ChartKind = "score" | "tasks" | "goals";
const W = 720;
const H = 142;
const LEFT = 44;
const RIGHT = W - 18;
const BOTTOM = H - 20;
const TOP = 12;

export function Trend({ points, kind }: { points: Bucket[]; kind: ChartKind }) {
  const [picked, setPicked] = useState<number | null>(null);
  const marks = points.map((point) =>
    kind === "score"
      ? point.score
      : kind === "tasks"
        ? point.done + point.late + point.missed + point.excused
        : point.goals_total
          ? (point.goals_done / point.goals_total) * 100
          : null,
  );
  const cap =
    kind === "tasks" ? Math.max(...marks.map((value) => value ?? 0), 1) : 100;
  const label =
    kind === "score"
      ? "Динамика дисциплины"
      : kind === "tasks"
        ? "Выполнение задач"
        : "Динамика целей";
  if (!marks.some((value) => value !== null && (kind !== "tasks" || value > 0)))
    return <p className="muted">За этот период данных для графика нет.</p>;
  const recent = marks.reduce<number>(
    (last, value, index) => (value === null ? last : index),
    0,
  );
  const index = Math.min(points.length - 1, picked ?? recent);
  const point = points[index];
  const x = (n: number) =>
    points.length === 1
      ? (LEFT + RIGHT) / 2
      : LEFT + (n * (RIGHT - LEFT)) / (points.length - 1);
  const y = (v: number) => BOTTOM - (v / cap) * (BOTTOM - TOP);
  const path = marks
    .map((value, i) =>
      value === null
        ? ""
        : `${i > 0 && marks[i - 1] !== null ? "L" : "M"}${x(i)} ${y(value)}`,
    )
    .join(" ");
  const width = Math.min(24, ((RIGHT - LEFT) / points.length) * 0.68);
  return (
    <div className="analytics-chart">
      <svg
        viewBox={`0 0 ${W} ${H}`}
        role="img"
        aria-label={label}
        onPointerMove={(event) => {
          const bounds = event.currentTarget.getBoundingClientRect();
          const px = ((event.clientX - bounds.left) * W) / bounds.width;
          setPicked(
            Math.max(
              0,
              Math.min(
                points.length - 1,
                Math.round(
                  ((px - LEFT) / (RIGHT - LEFT)) * (points.length - 1),
                ),
              ),
            ),
          );
        }}
      >
        {[0, 0.5, 1].map((fraction) => (
          <g key={fraction}>
            <line
              x1={LEFT}
              x2={RIGHT}
              y1={y(cap * fraction)}
              y2={y(cap * fraction)}
              className="chart-gridline"
            />
            <text x={LEFT - 8} y={y(cap * fraction) + 4} textAnchor="end">
              {kind === "tasks"
                ? Math.round(cap * fraction)
                : Math.round(cap * fraction) + "%"}
            </text>
          </g>
        ))}
        <line
          className="chart-cursor"
          x1={x(index)}
          x2={x(index)}
          y1={TOP}
          y2={BOTTOM}
        />
        {kind !== "tasks" && (
          <path d={path} fill="none" className="chart-line" />
        )}
        {kind !== "tasks" &&
          marks.map(
            (value, n) =>
              value !== null && (
                <circle
                  key={n}
                  cx={x(n)}
                  cy={y(value)}
                  r={n === index ? 4.5 : points.length > 45 ? 1.8 : 3}
                  className="chart-dot"
                />
              ),
          )}
        {kind === "tasks" &&
          points.map((bucket, n) => {
            let stack = 0;
            return (
              <g key={bucket.from}>
                {(["done", "late", "missed", "excused"] as const).map((key) => {
                  const end = (stack += bucket[key]);
                  return (
                    <rect
                      key={key}
                      className={"chart-bar chart-" + key}
                      x={x(n) - width / 2}
                      y={y(end)}
                      width={width}
                      height={y(0) - y(bucket[key])}
                    />
                  );
                })}
              </g>
            );
          })}
      </svg>
      <div className="chart-focus">
        {points.length > 1 && (
          <input
            type="range"
            min={0}
            max={points.length - 1}
            value={index}
            aria-label={label + ", выбрать дату"}
            onChange={(e) => setPicked(Number(e.target.value))}
          />
        )}
        <p className="muted">
          {formatRange(point)} ·{" "}
          <strong>
            {kind === "tasks"
              ? `вовремя ${point.done}, поздно ${point.late}, пропусков ${point.missed}, отмен ${point.excused}`
              : kind === "goals"
                ? `${point.goals_done} из ${point.goals_total}`
                : marks[index] === null
                  ? "Нет итогового процента"
                  : `${percent(marks[index])} · дней с оценкой ${point.scored}`}
          </strong>
        </p>
      </div>
    </div>
  );
}

export function Heatmap({ days }: { days: DayPoint[] }) {
  const [selected, setSelected] = useState<string>();
  const current = days.find((day) => day.date === selected) ?? days.at(-1);
  if (!current) return null;
  const leading = (new Date(days[0].date + "T12:00Z").getUTCDay() + 6) % 7;
  const status = (day: DayPoint) =>
    day.state === "missing"
      ? "Нет данных"
      : day.state === "open"
        ? "День открыт"
        : day.score === null
          ? "Без итогового процента"
          : percent(day.score);
  return (
    <>
      <div className="analysis-heatmap" aria-label="Дни выбранного месяца">
        {["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"].map((day) => (
          <small className="muted" key={day}>
            {day}
          </small>
        ))}
        {Array.from({ length: leading }, (_, index) => (
          <span aria-hidden="true" key={"blank-" + index} />
        ))}
        {days.map((day) => (
          <button
            key={day.date}
            type="button"
            aria-pressed={day.date === current.date}
            aria-label={formatDay(day.date) + ", " + status(day)}
            data-state={day.state}
            data-score={
              day.score === null ? "unknown" : Math.floor(day.score / 25)
            }
            onFocus={() => setSelected(day.date)}
            onPointerEnter={() => setSelected(day.date)}
            onClick={() => setSelected(day.date)}
            title={formatDay(day.date) + " · " + status(day)}
          >
            {Number(day.date.slice(-2))}
          </button>
        ))}
      </div>
      <p className="muted">
        {formatDay(current.date)} · {status(current)}
      </p>
    </>
  );
}

export function Ring({
  value,
  label,
}: {
  value: number | null;
  label: string;
}) {
  const progress = Math.max(0, Math.min(100, value ?? 0));
  return (
    <div className="analytics-ring" aria-label={label + " " + percent(value)}>
      <svg viewBox="0 0 100 100" aria-hidden="true">
        <circle cx="50" cy="50" r="42" className="ring-track" />
        {value !== null && (
          <circle
            cx="50"
            cy="50"
            r="42"
            pathLength="100"
            strokeDasharray={`${progress} 100`}
            transform="rotate(-90 50 50)"
            className="ring-progress"
          />
        )}
      </svg>
      <strong>{value === null ? "—" : formatNumber.format(value) + "%"}</strong>
    </div>
  );
}
