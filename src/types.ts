import type { GuideProgress } from "./help/model";

export type Theme = "dark" | "light";
export type PerformanceMode = "auto" | "premium" | "lite";
export type Route =
  | "day"
  | "builder"
  | "history"
  | "statistics"
  | "marathons"
  | "learning"
  | "goals"
  | "settings"
  | "help";
export interface PlanTask {
  id: string;
  title: string;
  description: string;
  required: number;
  start_min: number | null;
  end_min: number | null;
  end_day_offset: number;
  weekdays: number;
  once_on: string | null;
  parallel: number;
  position: number;
  grace_minutes: number | null;
  template_name: string;
  category: string | null;
  color: string | null;
}
export interface Goal {
  id: string;
  title: string;
  kind: "check" | "quantity" | "duration" | "composite";
  target: number | null;
  unit: string | null;
  required: number;
}
export interface Book {
  id: string;
  title: string;
  author: string | null;
  pages: number | null;
  current_page: number | null;
  status: string;
}
export interface Marathon {
  id: string;
  title: string;
  starts_on: string;
  ends_on: string;
  target: number;
}
export interface Direction {
  id: string;
  title: string;
  description: string;
}
export interface AppData {
  app_version: string;
  guide: GuideProgress;
  sqlite_version: string;
  theme: Theme;
  reduced_motion: boolean;
  performance_mode: PerformanceMode;
  onboarding: boolean;
  game_mode: boolean;
  window_route: Route;
  recorded_days: number;
}
export const weekdays = ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"];
export const timeLabel = (minute: number | null) =>
  minute === null
    ? "Без времени"
    : `${String(Math.floor(minute / 60) % 24).padStart(2, "0")}:${String(minute % 60).padStart(2, "0")}`;
