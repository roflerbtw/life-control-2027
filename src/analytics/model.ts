import { invoke } from "@tauri-apps/api/core";
import { timezone } from "../planner/model";

export type Period =
  | { kind: "today" | "week" | "month" | "year" | "all" }
  | { kind: "custom"; from: string; to: string };
export interface Range {
  from: string;
  to: string;
}
export interface Totals {
  average: number | null;
  closed: number;
  successful: number;
  with_target: number;
  scored: number;
  open: number;
  missing: number;
  zero: number;
  unscored: number;
  without_required: number;
  done: number;
  late: number;
  missed: number;
  excused: number;
  unfinished: number;
}
export interface Bucket extends Range {
  score: number | null;
  scored: number;
  done: number;
  late: number;
  missed: number;
  excused: number;
  goals_done: number;
  goals_total: number;
}
export interface DayPoint {
  date: string;
  state: "open" | "closed" | "missing";
  score: number | null;
  target: number | null;
}
export interface CategoryTime {
  name: string;
  planned: number | null;
  actual: number | null;
  measured: number;
  done: number;
  late: number;
  missed: number;
  excused: number;
}
export interface Report {
  range: Range;
  totals: Totals;
  previous: [Range, Totals] | null;
  trend: Bucket[];
  heatmap: DayPoint[];
  categories: CategoryTime[];
  missed_tasks: { name: string; count: number }[];
  reasons: { name: string; count: number }[];
  habits: {
    key: string;
    title: string;
    kind: string;
    scheduled: number;
    done: number;
    amount: number | null;
  }[];
  study: {
    learning: number | null;
    reading: number | null;
    lessons: number;
    readings: number;
    pages: number | null;
    finished_books: number;
    topics: [string,number][];
    trend: (Range & {learning: number | null; reading: number | null})[];
  };
  sleep: {
    planned: number;
    bed_known: number;
    wake_known: number;
    bed_on_time: number;
    wake_on_time: number;
    planned_seconds: number | null;
    actual_seconds: number | null;
  };
}
export interface Achievement {
  key: string;
  title: string;
  earned_at: number | null;
  active: boolean;
}
export type Metric =
  | "manual"
  | "goal_count"
  | "goal_seconds"
  | "habit_days"
  | "learning_seconds"
  | "reading_seconds";
export interface Objective {
  id?: string;
  title: string;
  metric: Metric;
  goal_id?: string;
  target: number;
  upper_target?: number;
  unit: string;
}
export interface Plan {
  id: string;
  title: string;
  description: string;
  starts_on: string;
  ends_on: string;
  target: number;
  state: "draft" | "active" | "completed" | "ended_early" | "cancelled";
  counted_until: string | null;
  revision: number;
  launched_at: number | null;
  finished_at: number | null;
}
export interface MarathonView extends Plan {
  total_days: number;
  calendar_day: number;
  elapsed_days: number;
  days_left: number;
  current_streak: number;
  best_streak: number;
  stats: Totals | null;
  trend: Bucket[];
  objectives: (Objective & { value: number | null })[];
  log: { at: number; operation: string; reason: string }[];
}
export const report = (period: Period, zone: string) =>
  invoke<Report>("analytics_report", { period, timezone: zone });
export const achievements = () =>
  invoke<Achievement[]>("analytics_achievements", { timezone: timezone() });
export const habitTrend = (range: Range, habit: Report["habits"][number]) =>
  invoke<Bucket[]>("analytics_habit_trend", {
    ...range,
    key: habit.key,
    kind: habit.kind,
  });
export const plans = () => invoke<Plan[]>("marathon_plans");
export const viewPlan = (id: string, zone: string) =>
  invoke<MarathonView>("marathon_view", { id, timezone: zone });
export const changePlan = (command: Record<string, unknown>) =>
  invoke<string>("marathon_change", { command, timezone: timezone() });
export const formatNumber = new Intl.NumberFormat("ru-RU", {
  maximumFractionDigits: 2,
});
export const formatDay = (iso: string) =>
  new Date(iso + "T12:00Z").toLocaleDateString("ru-RU", { timeZone: "UTC" });
export const formatRange = (r: Range) =>
  r.from === r.to
    ? formatDay(r.from)
    : formatDay(r.from) + " – " + formatDay(r.to);
export const secondsMetric = (metric: Metric) =>
  ["goal_seconds", "learning_seconds", "reading_seconds"].includes(metric);
