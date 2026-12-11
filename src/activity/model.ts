import { invoke } from "@tauri-apps/api/core";
import type { Kind } from "../system/model";

export const roles = { other: "Общее", work: "Работа", game: "Игры" } as const;
export type Role = keyof typeof roles;
export type Category = {
  name: string;
  role: Role;
  schedule_category: string | null;
};
export type Config = {
  enabled: boolean;
  idle_seconds: number;
  auto_game: boolean;
  game_alerts: { important: boolean; kinds: Kind[] };
  categories: Category[];
  apps: { executable: string; category: string }[];
  exclusions: string[];
};
export type ActivityState = {
  config: Config;
  automatic_game_active: boolean;
  applications: {
    executable: string;
    state: "active" | "idle" | "background" | "closed";
  }[];
};
export type Totals = {
  active_ms: number;
  idle_ms: number;
  work_ms: number;
  game_ms: number;
};
export type Segment = {
  start_ms: number;
  end_ms: number;
  state: "active" | "idle";
  executable: string | null;
  category: string | null;
};
export type ActivityReport = {
  enabled: boolean;
  current: Totals;
  previous: Totals;
  previous_from: string;
  previous_to: string;
  days: { date: string; through: string; active_ms: number; idle_ms: number }[];
  apps: { name: string; ms: number }[];
  categories: { name: string; ms: number; schedule_category: string | null }[];
  segments: Segment[];
  next_before: number | null;
};

export const state = () => invoke<ActivityState>("activity_state");
export const save = (config: Config) =>
  invoke<ActivityState>("activity_save", { config });
export const clear = () => invoke("activity_delete_history");
export const pick = () => invoke<string | null>("activity_pick");
export const report = (
  zone: string,
  from: string,
  to: string,
  before?: number,
) =>
  invoke<ActivityReport>("activity_report", {
    zone,
    from,
    to,
    before: before ?? null,
  });

export function duration(ms: number) {
  const seconds = Math.round(ms / 1000);
  if (seconds < 60) return seconds + " с";
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return minutes + " мин";
  return Math.floor(minutes / 60) + " ч " + (minutes % 60) + " мин";
}
