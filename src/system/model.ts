import { invoke } from "@tauri-apps/api/core";

export const kinds = {
  approach: "Приближение задачи",
  start: "Начало задачи",
  end: "Окончание задачи",
  overdue: "Незавершённая обязательная задача",
  goal: "Привычки и свободные цели",
  study: "Обучение и чтение",
  focus: "Интервалы концентрации",
  end_day: "Завершение дня",
  custom: "Личные напоминания",
} as const;
export type Kind = keyof typeof kinds;
export type Settings = {
  notifications: boolean;
  kinds: Kind[];
  sound: boolean;
  lead_minutes: number;
  repeat_minutes: number;
  snooze_minutes: number;
  goals_at: number;
  end_day_at: number;
  quiet: boolean;
  quiet_hours: [number, number] | null;
  allow_important: boolean;
  game: boolean;
  close_behavior: "ask" | "tray" | "exit";
  autostart: boolean;
  autostart_tray: boolean;
};
export type Personal = {
  id: string | null;
  title: string;
  date: string;
  minute: number;
  weekdays: number;
  important: boolean;
  enabled: boolean;
};
export type System = {
  settings: Settings;
  personal: Personal[];
  autostart_registered: boolean;
  last_error: string | null;
};
export type Target = {
  route: "day" | "learning" | "settings";
  task: string | null;
  confirm: boolean;
};
export const systemState = () => invoke<System>("system_state");
export const systemSave = (settings: Settings) =>
  invoke("system_save", { settings });
export const systemTarget = () => invoke<Target | null>("system_take_target");
export const systemTest = () => invoke("system_test");
export const savePersonal = (draft: Personal) =>
  invoke("system_personal", { command: { op: "save", draft } });
export const deletePersonal = (id: string) =>
  invoke("system_personal", { command: { op: "delete", id } });

export const minuteOfDay = (value: string) => {
  const [hours, minutes] = value.split(":").map(Number);
  return hours * 60 + minutes;
};
export const showTime = (minute: number) =>
  [Math.floor(minute / 60), minute % 60]
    .map((value) => String(value).padStart(2, "0"))
    .join(":");
