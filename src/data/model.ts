import { invoke } from "@tauri-apps/api/core";

export type BackupSettings = {
  automatic: boolean;
  every_hours: number;
  retain_days: number;
  folder: string | null;
};
export const kindNames = {
  manual: "Ручная",
  automatic: "Автоматическая",
  before_restore: "Перед восстановлением",
  before_reset: "Перед сбросом",
};
export type Manifest = {
  format: number;
  schema: number;
  app_version: string;
  created: number;
  bytes: number;
  sha256: string;
  kind: keyof typeof kindNames;
};
export type Entry = {
  path: string;
  size: number;
  created: number;
  manifest: Manifest | null;
};
export type Status = {
  database: string;
  database_bytes: number;
  journal_bytes: number;
  folder: string;
  settings: BackupSettings;
  last_success: number | null;
  last_error: string | null;
  copies: Entry[];
};
export type Preview = {
  manifest: Manifest;
  days: number;
  tasks: number;
  books: number;
  sessions: number;
  marathons: number;
  activity_intervals: number;
  personal_reminders: number;
};
type RestoreResult = { before: { path: string }; warning: string | null };
export type Removal = "activity" | "reminders" | "covers";
export type Export =
  | { kind: "personal" | "templates" }
  | { kind: "statistics_json" | "statistics_csv"; from: string; to: string };

export const status = () => invoke<Status>("data_status");
export const choose = (archive: boolean) =>
  invoke<string | null>("data_choose", { archive });
export const saveBackupSettings = (settings: BackupSettings) =>
  invoke("data_save_settings", { settings });
export const backup = () =>
  invoke<{ path: string; manifest: Manifest }>("data_backup");
export const preview = (path: string) =>
  invoke<Preview>("data_preview", { path });
export const restore = (path: string, sha256: string) =>
  invoke<RestoreResult>("data_restore", { path, sha256 });
export const reset = (confirmation: string) =>
  invoke<RestoreResult>("data_reset", { confirmation });
export const exportTo = (folder: string, kind: Export) =>
  invoke<string>("data_export", { folder, kind });
export const remove = (items: Removal[]) => invoke("data_delete", { items });
export const resetSection = (section: string) =>
  invoke("data_reset_section", { section });
export const basename = (path: string) => path.split(/[\\/]/).at(-1) ?? path;
export const displayPath = (path: string) =>
  path.startsWith("\\\\?\\") ? path.slice(4) : path;
export const size = (bytes: number) =>
  bytes >= 1024 * 1024
    ? new Intl.NumberFormat("ru-RU", { maximumFractionDigits: 2 }).format(
        bytes / (1024 * 1024),
      ) + " МиБ"
    : bytes >= 1024
      ? new Intl.NumberFormat("ru-RU", { maximumFractionDigits: 1 }).format(
          bytes / 1024,
        ) + " КиБ"
      : bytes + " Б";
export const date = (seconds: number) =>
  new Date(seconds * 1000).toLocaleString("ru-RU");
