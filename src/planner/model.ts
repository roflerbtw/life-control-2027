import { invoke } from "@tauri-apps/api/core";

export const weekdays = ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"];
export const allDays = [1, 2, 3, 4, 5, 6, 7];
export const timezone = () =>
  Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";
export const localDay = (date: Date) =>
  new Intl.DateTimeFormat("sv-SE").format(date);
export const time = (stamp: number | null) =>
  stamp === null
    ? ""
    : new Date(stamp * 1000).toLocaleTimeString("ru-RU", {
        hour: "2-digit",
        minute: "2-digit",
      });
export const optional = (value: string) => value.trim() || null;

export interface Category {
  id: string;
  name: string;
  color: string;
  icon: string;
}
export interface Rules {
  on_time: number;
  late: number;
  missed: number;
  grace_minutes: number;
}
export interface Schedule {
  id: string;
  name: string;
  weekdays: number[];
}
export interface Task {
  id: string;
  title: string;
  description: string;
  category: string | null;
  required: boolean;
  start: string | null;
  end: string | null;
  end_day_offset: number;
  duration_minutes: number | null;
  once_on: string | null;
  active_from: string | null;
  active_until: string | null;
  point_event: boolean;
  wake_day: boolean;
  parallel: boolean;
  grace_minutes: number | null;
  subtasks: string[];
  reminders: number[];
  weekdays: number[];
  color: string | null;
  icon: string | null;
  comment: string | null;
  fold: string | null;
}
export type Kind = "check" | "quantity" | "duration" | "composite";
export interface Part {
  title: string;
  target: number;
}
export interface Goal {
  id: string;
  title: string;
  kind: Kind;
  required: boolean;
  target: number | null;
  unit: string | null;
  config: {
    weekdays?: number[];
    once_on?: string | null;
    active_from?: string | null;
    active_until?: string | null;
    deadline?: string | null;
    parts?: Part[];
    sets?: number;
    reps?: number;
  } & Record<string, unknown>;
}
export interface Catalog {
  schedules: Schedule[];
  categories: Category[];
  goals: Goal[];
  rules: Rules;
}
export interface DayTask {
  id: string;
  day: string;
  title: string;
  description: string;
  category: string | null;
  category_name: string | null;
  color: string | null;
  icon: string | null;
  required: boolean;
  planned_start: number | null;
  planned_end: number | null;
  deadline: number | null;
  point_event: boolean;
  actual_start: number | null;
  actual_end: number | null;
  actual_seconds: number | null;
  study_seconds: number | null;
  marked_at: number | null;
  event_at: number | null;
  status: string;
  reason: string | null;
  comment: string;
  parallel: boolean;
  grace_minutes: number | null;
  duration_minutes: number | null;
  revision: number;
  subtasks: { id: string; title: string; completed: boolean }[];
  reminders: number[];
  goal_id: string | null;
  sleep: {
    planned_bed: number;
    planned_wake: number;
    actual_bed: number | null;
    actual_wake: number | null;
  } | null;
}
export interface DayGoal {
  id: string;
  task_id: string;
  title: string;
  kind: Kind;
  unit: string | null;
  target_count: number | null;
  target_seconds: number | null;
  parts: Part[];
  progress: number[];
  status: string;
  required: boolean;
}
export interface DayView {
  date: string;
  timezone: string;
  now: number;
  tasks: DayTask[];
  goals: DayGoal[];
  rules: Rules;
  score: number | null;
  required: number;
  completed: number;
  completed_required: number;
  waiting: number;
  missed: number;
  excused: number;
  state: "open" | "closed" | null;
}
export const emptyTask: Task = {
  id: "",
  title: "",
  description: "",
  category: null,
  required: true,
  start: null,
  end: null,
  end_day_offset: 0,
  duration_minutes: null,
  once_on: null,
  active_from: null,
  active_until: null,
  point_event: false,
  wake_day: false,
  parallel: false,
  grace_minutes: null,
  subtasks: [],
  reminders: [],
  weekdays: allDays,
  color: null,
  icon: null,
  comment: null,
  fold: null,
};
export const loadCatalog = () => invoke<Catalog>("planner_catalog");
export const loadTasks = (schedule: string) =>
  invoke<Task[]>("planner_tasks", { schedule });
export const loadDay = (preview = false) =>
  invoke<DayView>("planner_day", { timezone: timezone(), preview });
export const change = (command: Record<string, unknown>) =>
  invoke<string | null>("planner_change", {
    change: command,
    timezone: timezone(),
  });
export const dayChange = (action: Record<string, unknown>) =>
  change({ op: "day", action });
export const statusNames: Record<string, string> = {
  pending: "Ожидает",
  active: "Начато",
  done: "Выполнено",
  late: "С опозданием",
  missed: "Пропущено",
  excused: "Уважительный пропуск",
  rescheduled: "Перенесено",
};
export const kindNames: Record<Kind, string> = {
  check: "Отметка",
  quantity: "Количество",
  duration: "Продолжительность",
  composite: "Составная цель",
};
