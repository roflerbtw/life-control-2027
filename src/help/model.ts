export const sections = [
  "day",
  "builder",
  "history",
  "statistics",
  "marathons",
  "learning",
  "goals",
  "settings",
] as const;
export type Section = (typeof sections)[number];

export interface GuideProgress {
  status: "new" | "active" | "complete" | "skipped";
  step: number;
  seen: number;
}

export type GuideAction =
  | { op: "start" | "complete" | "skip" }
  | { op: "step"; index: number }
  | { op: "seen"; section: Section };

export const initialGuide: GuideProgress = { status: "new", step: 0, seen: 0 };

export const tourRoutes = [
  "builder",
  "builder",
  "day",
  "day",
  "goals",
  "marathons",
  "learning",
  "settings",
] as const;

export const sectionHelp = {
  day: {
    article: "today",
    hint: "Здесь отмечают выполнение задач, сверяют цели и завершают день.",
  },
  builder: {
    article: "schedule",
    hint: "Создайте недельный шаблон, затем добавьте задачи для нужных дней.",
  },
  history: {
    article: "history",
    hint: "Выберите дату, чтобы открыть итог дня и журнал исправлений.",
  },
  statistics: {
    article: "statistics",
    hint: "Сравните периоды и проверьте, из каких записей складываются показатели.",
  },
  marathons: {
    article: "marathons",
    hint: "Задайте период, условия успеха и цели марафона.",
  },
  learning: {
    article: "study",
    hint: "Создайте направление или добавьте книгу, чтобы запустить таймер.",
  },
  goals: {
    article: "goals",
    hint: "Выберите отметку, количество, время или составную цель.",
  },
  settings: {
    article: "appearance",
    hint: "Через поиск можно найти режим оформления, уведомления и резервные копии.",
  },
} as const;
