import { invoke } from "@tauri-apps/api/core";

export type Kind = "learning" | "reading";
export type Subject = { kind: Kind; id: string };
export type TaskChoice = { id: string; title: string };
export type TaskSeed = TaskChoice & { day: string; subject: Subject | null };
export type Link = { subject: Subject; title: string };
export type ReadingStatus = "planned" | "reading" | "paused" | "finished";
export type DirectionStatus = "active" | "paused" | "finished";
export type Focus = { work_seconds: number; rest_seconds: number };
export type Timer = {
  id: string;
  title: string;
  subject: Subject;
  task_id: string | null;
  planned_seconds: number | null;
  focus: Focus | null;
  state: "running" | "paused" | "recovery";
  seconds: number;
  phase_seconds: number;
  rest: boolean;
};
export type DirectionDraft = {
  title: string;
  description: string;
  color: string;
  icon: string;
  starts_on: string | null;
  target_seconds: number | null;
  topics: string;
  notes: string;
  status: DirectionStatus;
};
export type BookDraft = {
  title: string;
  author: string | null;
  genre: string;
  description: string;
  pages: number | null;
  current_page: number | null;
  starts_on: string | null;
  finished_on: string | null;
  rating: number | null;
  notes: string;
  status: ReadingStatus;
};
export type Direction = DirectionDraft & {
  id: string;
  archived: boolean;
  seconds: number | null;
  sessions: number;
};
export type Book = BookDraft & {
  id: string;
  archived: boolean;
  seconds: number | null;
  has_cover: boolean;
  runs: number;
  recorded_pages: boolean;
};
export type Catalog = { directions: Direction[]; books: Book[] };
export type Cover = { mime: string; data: number[] };
export type Details = {
  seconds: number | null;
  topic: string | null;
  notes: string;
  page_from: number | null;
  page_to: number | null;
};
export type Session = Details & {
  id: string;
  day: string;
  started_at: number;
  title: string;
  kind: Kind;
  source: string;
  run: string | null;
  task: string | null;
  planned_seconds: number | null;
  revision: number | null;
};
export type HistoryPage = {
  entries: Session[];
  more: boolean;
  runs: {
    id: string;
    starts_on: string | null;
    finished_on: string | null;
    current: boolean;
  }[];
};
export type Control = "pause" | "resume" | "rest" | "work" | "cancel";
export type Command =
  | { op: "save_direction"; id: string | null; draft: DirectionDraft }
  | {
      op: "save_book";
      id: string | null;
      draft: BookDraft;
      cover: Cover | null;
      remove_cover: boolean;
    }
  | { op: "archive"; subject: Subject; archived: boolean }
  | { op: "delete"; subject: Subject }
  | { op: "reread"; id: string }
  | {
      op: "link";
      template_id: string | null;
      task_id: string | null;
      subject: Subject | null;
    }
  | {
      op: "start";
      subject: Subject;
      task_id: string | null;
      planned_seconds: number | null;
      focus: Focus | null;
    }
  | { op: "control"; id: string; action: Control }
  | { op: "finish"; id: string; details: Details }
  | {
      op: "log";
      subject: Subject;
      date: string;
      start: string;
      task_id: string | null;
      planned_seconds: number | null;
      details: Details;
    }
  | {
      op: "correct";
      id: string;
      revision: number;
      reason: string;
      details: Details;
    };

export const directionStatus = {
  active: "Активно",
  paused: "Приостановлено",
  finished: "Завершено",
};
export const readingStatus = {
  planned: "Хочу прочитать",
  reading: "Читаю",
  paused: "Приостановлена",
  finished: "Прочитана",
};
export const studyCatalog = () => invoke<Catalog>("study_catalog");
export const studyTimer = () => invoke<Timer | null>("study_timer");
export const studyCover = (id: string) =>
  invoke<Cover | null>("study_cover", { id });
export const studyTasks = (date: string) =>
  invoke<TaskChoice[]>("study_tasks", { date });
export const studyLink = (id: string, template: boolean) =>
  invoke<Link | null>("study_link", { id, template });
export const studyHistory = (subject: Subject, offset: number) =>
  invoke<HistoryPage>("study_history", { subject, offset });
export const studyChange = (command: Command, timezone: string) =>
  invoke<{ id: string | null; timer: Timer | null }>("study_change", {
    command,
    timezone,
  });

export function duration(seconds: number | null) {
  if (seconds === null) return "—";
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  const part = seconds % 60;
  return (
    [hours && `${hours} ч`, minutes && `${minutes} мин`, part && `${part} с`]
      .filter(Boolean)
      .join(" ") || "0 с"
  );
}

export function clockText(seconds: number) {
  return [
    Math.floor(seconds / 3600),
    Math.floor((seconds % 3600) / 60),
    seconds % 60,
  ]
    .map((value) => String(value).padStart(2, "0"))
    .join(":");
}

const russianCount = new Intl.PluralRules("ru");
export function counted(
  count: number,
  words: readonly [string, string, string],
) {
  const form = russianCount.select(count);
  const word = form === "one" ? words[0] : form === "few" ? words[1] : words[2];
  return `${count} ${word}`;
}
