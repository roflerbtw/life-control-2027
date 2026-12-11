import { invoke } from "@tauri-apps/api/core";
import { timezone } from "../planner/model";
import type { DayGoal, DayTask, Rules } from "../planner/model";

export interface CalendarDay {
  date: string;
  state: "open" | "closed";
  score: number | null;
  target: number | null;
}
export interface DayResult {
  revision: number;
  recorded_at: number;
  score: number | null;
  target: number | null;
  accountable: number;
  on_time: number;
  late: number;
  missed: number | null;
  excused: number;
}
export interface Move {
  task_id: string;
  moved_at: number;
  old_start: number | null;
  old_end: number | null;
  new_start: number;
  new_end: number;
  reason: string;
}
export interface HistoryDay {
  default_target: number;
  date: string;
  timezone: string;
  state: "open" | "closed";
  notes: string;
  revision: number;
  template_name: string | null;
  tasks: DayTask[];
  goals: DayGoal[];
  moves: Move[];
  rules: Rules;
  result: DayResult | null;
}
export interface AuditEntry {
  id: number;
  entity: string;
  entity_id: string;
  operation: string;
  recorded_at: number;
  reason: string;
  before: unknown;
  after: unknown;
}
export const loadMonth = (year: number, month: number) =>
  invoke<CalendarDay[]>("history_month", { year, month });
export const historyDay = (date: string) =>
  invoke<HistoryDay | null>("history_detail", { date });
export const historyAudit = (date: string, before: number | null) =>
  invoke<AuditEntry[]>("history_audit", { date, before });
export const historyChange = (command: Record<string, unknown>) =>
  invoke<void>("history_change", { command, timezone: timezone() });
export const pending = (task: DayTask) =>
  ["pending", "active", "rescheduled"].includes(task.status);
export const percent = (value: number | null) =>
  value === null
    ? "—"
    : new Intl.NumberFormat("ru-RU", {
        style: "percent",
        maximumFractionDigits: 1,
      }).format(value / 100);
export const longDate = (iso: string) =>
  new Date(iso + "T12:00Z").toLocaleDateString("ru-RU", {
    weekday: "long",
    year: "numeric",
    month: "long",
    day: "numeric",
    timeZone: "UTC",
  });
export function stamp(value: number | null, zone: string, full = false) {
  if (value === null) return "—";
  return new Date(value * 1000).toLocaleString("ru-RU", {
    timeZone: zone,
    day: "2-digit",
    month: "2-digit",
    year: full ? "numeric" : undefined,
    hour: "2-digit",
    minute: "2-digit",
  });
}
export function stampInput(value: number | null, zone: string) {
  if (value === null) return "";
  const parts = new Intl.DateTimeFormat("en-CA", {
    timeZone: zone,
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    hourCycle: "h23",
  }).formatToParts(new Date(value * 1000));
  const at = (key: string) =>
    parts.find((part) => part.type === key)?.value ?? "";
  return (
    at("year").padStart(4, "0") +
    "-" +
    at("month") +
    "-" +
    at("day") +
    "T" +
    at("hour") +
    ":" +
    at("minute") +
    ":" +
    at("second")
  );
}
export function duration(seconds: number | null) {
  if (seconds === null) return "—";
  const h = Math.floor(seconds / 3600);
  const m = Math.floor(seconds / 60) % 60;
  return (
    [
      h ? h + " ч" : "",
      m ? m + " мин" : "",
      seconds % 60 ? (seconds % 60) + " с" : "",
    ]
      .filter(Boolean)
      .join(" ") || "0 мин"
  );
}
