import { useEffect, useState } from "react";
import {
  BookOpen,
  Code2,
  Languages,
  Lightbulb,
  Music2,
  Target,
} from "lucide-react";
import { FormDialog, field, numberField } from "../planner/forms";
import { optional, time, timezone } from "../planner/model";
import {
  directionStatus,
  readingStatus,
  studyCatalog,
  studyChange,
  studyCover,
  studyLink,
  studyTasks,
} from "./model";
import type {
  Book,
  Catalog,
  Command,
  Details,
  Direction,
  Session,
  Subject,
  TaskChoice,
  TaskSeed,
  Timer,
} from "./model";

type Submit = (command: Command) => Promise<unknown>;
type Dialog = { close: () => void; submit: Submit };
const maxMinutes = 7 * 24 * 60;
export const directionIcons = {
  book: BookOpen,
  code: Code2,
  language: Languages,
  light: Lightbulb,
  music: Music2,
  target: Target,
};
const iconNames = {
  book: "Книга",
  code: "Код",
  language: "Язык",
  light: "Идея",
  music: "Музыка",
  target: "Цель",
};

function choices(values: Record<string, string>) {
  return Object.entries(values).map(([id, title]) => (
    <option key={id} value={id}>
      {title}
    </option>
  ));
}

function minutes(values: FormData, key: string) {
  const value = numberField(values, key);
  return value == null ? null : Math.round(value * 60);
}

export function DirectionForm({
  card,
  close,
  submit,
}: Dialog & { card?: Direction }) {
  return (
    <FormDialog
      title={card ? "Изменить направление" : "Новое направление"}
      onClose={close}
      wide
      save={(values) =>
        submit({
          op: "save_direction",
          id: card?.id ?? null,
          draft: {
            title: field(values, "title"),
            description: field(values, "description"),
            color: field(values, "color"),
            icon: field(values, "icon"),
            starts_on: optional(field(values, "starts_on")),
            target_seconds: minutes(values, "target"),
            topics: field(values, "topics"),
            notes: field(values, "notes"),
            status: field(values, "status") as Direction["status"],
          },
        })
      }
    >
      <label>
        Название
        <input
          name="title"
          autoFocus
          required
          maxLength={120}
          defaultValue={card?.title}
        />
      </label>
      <label>
        Описание
        <textarea
          name="description"
          rows={2}
          maxLength={4096}
          defaultValue={card?.description}
        />
      </label>
      <div className="form-grid">
        <label>
          Дата начала
          <input
            name="starts_on"
            type="date"
            defaultValue={card?.starts_on ?? undefined}
          />
        </label>
        <label>
          Цель, мин
          <input
            name="target"
            type="number"
            min={1}
            max={5_256_000}
            defaultValue={
              card?.target_seconds
                ? Math.round(card.target_seconds / 60)
                : undefined
            }
          />
        </label>
        <label>
          Статус
          <select name="status" defaultValue={card?.status ?? "active"}>
            {choices(directionStatus)}
          </select>
        </label>
        <label>
          Значок
          <select name="icon" defaultValue={card?.icon ?? "book"}>
            {choices(iconNames)}
          </select>
        </label>
        <label>
          Цвет
          <input
            name="color"
            type="color"
            defaultValue={card?.color ?? "#8962DC"}
          />
        </label>
      </div>
      <label>
        Изучаемые темы
        <textarea
          name="topics"
          rows={2}
          maxLength={4096}
          defaultValue={card?.topics}
        />
      </label>
      <label>
        Заметки
        <textarea
          name="notes"
          rows={2}
          maxLength={4096}
          defaultValue={card?.notes}
        />
      </label>
    </FormDialog>
  );
}

export function BookCover({ book }: { book: Book }) {
  const [src, setSrc] = useState("");
  useEffect(() => {
    if (!book.has_cover) return;
    const reader = new FileReader();
    let active = true;
    reader.onload = () => {
      if (active && typeof reader.result === "string") setSrc(reader.result);
    };
    void studyCover(book.id)
      .then((cover) => {
        if (active && cover)
          reader.readAsDataURL(
            new Blob([Uint8Array.from(cover.data)], { type: cover.mime }),
          );
      })
      .catch(() => undefined);
    return () => {
      active = false;
      if (reader.readyState === FileReader.LOADING) reader.abort();
    };
  }, [book.id, book.has_cover]);
  return src ? (
    <img className="study-cover" src={src} alt={`Обложка «${book.title}»`} />
  ) : null;
}

export function BookForm({
  card,
  today,
  close,
  submit,
}: Dialog & { card?: Book; today: string }) {
  const [status, setStatus] = useState(card?.status ?? "planned");
  return (
    <FormDialog
      title={card ? "Изменить книгу" : "Новая книга"}
      onClose={close}
      wide
      save={async (values) => {
        const file = values.get("cover");
        let cover = null;
        if (file instanceof File && file.size) {
          if (
            file.size > 524288 ||
            !["image/png", "image/jpeg", "image/webp"].includes(file.type)
          ) {
            throw new Error("Выбери PNG, JPEG или WebP до 512 КиБ.");
          }
          cover = {
            mime: file.type,
            data: [...new Uint8Array(await file.arrayBuffer())],
          };
        }
        return submit({
          op: "save_book",
          id: card?.id ?? null,
          cover,
          remove_cover: values.has("remove_cover"),
          draft: {
            title: field(values, "title"),
            author: optional(field(values, "author")),
            genre: field(values, "genre"),
            description: field(values, "description"),
            pages: numberField(values, "pages"),
            current_page: numberField(values, "current_page"),
            starts_on: optional(field(values, "starts_on")),
            finished_on: optional(field(values, "finished_on")),
            rating: numberField(values, "rating"),
            notes: field(values, "notes"),
            status,
          },
        });
      }}
    >
      <label>
        Название
        <input
          name="title"
          autoFocus
          required
          maxLength={120}
          defaultValue={card?.title}
        />
      </label>
      <div className="form-grid">
        <label>
          Автор
          <input
            name="author"
            maxLength={200}
            defaultValue={card?.author ?? undefined}
          />
        </label>
        <label>
          Жанр
          <input name="genre" maxLength={150} defaultValue={card?.genre} />
        </label>
        <label>
          Всего страниц
          <input
            name="pages"
            type="number"
            min={1}
            max={10000000}
            defaultValue={card?.pages ?? undefined}
          />
        </label>
        <label>
          Текущая страница
          <input
            name="current_page"
            type="number"
            min={0}
            max={10000000}
            readOnly={card?.recorded_pages}
            defaultValue={card?.current_page ?? undefined}
          />
        </label>
        <label>
          Статус
          <select
            name="status"
            value={status}
            onChange={(e) => setStatus(e.target.value as Book["status"])}
          >
            {choices(readingStatus)}
          </select>
        </label>
        <label>
          Оценка
          <select name="rating" defaultValue={card?.rating ?? ""}>
            <option value="">Без оценки</option>
            {[1, 2, 3, 4, 5].map((n) => (
              <option key={n}>{n}</option>
            ))}
          </select>
        </label>
        <label>
          Начато
          <input
            name="starts_on"
            type="date"
            defaultValue={card?.starts_on ?? undefined}
          />
        </label>
        {status === "finished" && (
          <label>
            Завершено
            <input
              name="finished_on"
              type="date"
              max={today}
              defaultValue={
                card?.finished_on ??
                (card?.status === "finished" ? undefined : today)
              }
            />
          </label>
        )}
      </div>
      <label>
        Описание
        <textarea
          name="description"
          rows={2}
          maxLength={4096}
          defaultValue={card?.description}
        />
      </label>
      <label>
        Заметки
        <textarea
          name="notes"
          rows={2}
          maxLength={4096}
          defaultValue={card?.notes}
        />
      </label>
      <label>
        Локальная обложка, до 512 КиБ
        <input
          name="cover"
          type="file"
          accept="image/png,image/jpeg,image/webp"
        />
      </label>
      {card?.has_cover && (
        <label className="planner-check">
          <input name="remove_cover" type="checkbox" /> Убрать сохранённую
          обложку
        </label>
      )}
    </FormDialog>
  );
}

function SubjectOptions({ catalog }: { catalog: Catalog }) {
  return (
    <>
      <optgroup label="Направления">
        {catalog.directions
          .filter((card) => !card.archived)
          .map((card) => (
            <option value={`learning:${card.id}`} key={card.id}>
              {card.title}
            </option>
          ))}
      </optgroup>
      <optgroup label="Книги">
        {catalog.books
          .filter((card) => !card.archived)
          .map((card) => (
            <option value={`reading:${card.id}`} key={card.id}>
              {card.title}
            </option>
          ))}
      </optgroup>
    </>
  );
}

function pick(value: string) {
  if (!value) return null;
  const separator = value.indexOf(":");
  return {
    kind: value.slice(0, separator) as Subject["kind"],
    id: value.slice(separator + 1),
  };
}

const subjectKey = (subject: Subject | null) =>
  subject ? `${subject.kind}:${subject.id}` : "";

export function TaskLinkForm({
  id,
  title,
  template,
  close,
  openStudy,
}: {
  id: string;
  title: string;
  template: boolean;
  close: () => void;
  openStudy?: (subject: Subject | null) => void;
}) {
  const [data, setData] = useState<{
    catalog: Catalog;
    current: Subject | null;
  }>();
  const [error, setError] = useState("");
  useEffect(() => {
    let active = true;
    void Promise.all([studyCatalog(), studyLink(id, template)])
      .then(([catalog, link]) => {
        if (active) setData({ catalog, current: link?.subject ?? null });
      })
      .catch((cause) => {
        if (active) setError(String(cause));
      });
    return () => {
      active = false;
    };
  }, [id, template]);
  return (
    <FormDialog
      title="Связь с обучением или чтением"
      onClose={close}
      submit={openStudy ? "Сохранить и открыть" : "Сохранить"}
      save={async (values) => {
        if (!data) throw new Error(error || "Подожди загрузку списка.");
        const subject = pick(field(values, "subject"));
        await studyChange(
          {
            op: "link",
            task_id: template ? null : id,
            template_id: template ? id : null,
            subject,
          },
          timezone(),
        );
        openStudy?.(subject);
      }}
    >
      <p>{title}</p>
      {data ? (
        <label>
          Направление или книга
          <select name="subject" defaultValue={subjectKey(data.current)}>
            <option value="">Без связи</option>
            <SubjectOptions catalog={data.catalog} />
          </select>
        </label>
      ) : (
        <p role={error ? "alert" : "status"}>
          {error || "Загружаем направления и книги…"}
        </p>
      )}
    </FormDialog>
  );
}

function TaskOptions({ day, seed }: { day: string; seed?: TaskSeed }) {
  const [result, setResult] = useState<{
    day: string;
    tasks: TaskChoice[];
    error: string;
  }>();
  useEffect(() => {
    let active = true;
    void studyTasks(day)
      .then((tasks) => {
        if (active) setResult({ day, tasks, error: "" });
      })
      .catch((cause) => {
        if (active) setResult({ day, tasks: [], error: String(cause) });
      });
    return () => {
      active = false;
    };
  }, [day]);
  const current = result?.day === day ? result : null;
  const selected = seed?.day === day ? seed : undefined;
  const tasks = current?.tasks ?? [];
  return (
    <label>
      Связать с задачей расписания
      <select name="task" key={day} defaultValue={selected?.id ?? ""}>
        <option value="">Без задачи</option>
        {selected && !tasks.some((t) => t.id === selected.id) && (
          <option value={selected.id}>{selected.title}</option>
        )}
        {tasks.map((task) => (
          <option value={task.id} key={task.id}>
            {task.title}
          </option>
        ))}
      </select>
      {current?.error && <span role="alert">{current.error}</span>}
    </label>
  );
}

export function StartForm({
  subject,
  catalog,
  seed,
  today,
  close,
  submit,
}: Dialog & {
  subject: Subject;
  catalog: Catalog;
  seed?: TaskSeed;
  today: string;
}) {
  const [focus, setFocus] = useState(false);
  return (
    <FormDialog
      title={subject.kind === "learning" ? "Начать занятие" : "Начать чтение"}
      onClose={close}
      submit="Запустить таймер"
      save={(values) =>
        submit({
          op: "start",
          subject: pick(field(values, "subject")) ?? subject,
          task_id: optional(field(values, "task")),
          planned_seconds: minutes(values, "planned"),
          focus: focus
            ? {
                work_seconds: minutes(values, "work") ?? 1500,
                rest_seconds: minutes(values, "rest") ?? 300,
              }
            : null,
        })
      }
    >
      <label>
        Занятие
        <select name="subject" defaultValue={subjectKey(subject)}>
          <SubjectOptions catalog={catalog} />
        </select>
      </label>
      <TaskOptions day={seed?.day ?? today} seed={seed} />
      <label>
        Плановое время, мин
        <input name="planned" type="number" min={1} max={maxMinutes} />
      </label>
      <label className="planner-check">
        <input
          type="checkbox"
          checked={focus}
          onChange={(e) => setFocus(e.target.checked)}
        />{" "}
        Режим концентрации
      </label>
      {focus && (
        <div className="form-grid">
          <label>
            Работа, мин
            <input
              name="work"
              type="number"
              required
              min={1}
              max={240}
              defaultValue={25}
            />
          </label>
          <label>
            Отдых, мин
            <input
              name="rest"
              type="number"
              required
              min={1}
              max={120}
              defaultValue={5}
            />
          </label>
        </div>
      )}
    </FormDialog>
  );
}

export function SessionForm({
  subject,
  today,
  seed,
  timer,
  record,
  close,
  submit,
}: Dialog & {
  subject: Subject;
  today: string;
  seed?: TaskSeed;
  timer?: Timer;
  record?: Session;
}) {
  const historical = !timer && !record;
  const [day, setDay] = useState(seed?.day ?? today);
  const confirmed = timer?.seconds ?? record?.seconds;
  return (
    <FormDialog
      title={
        timer
          ? "Завершить занятие"
          : record
            ? "Исправить запись"
            : "Добавить запись"
      }
      onClose={close}
      wide
      save={(values) => {
        const mins = numberField(values, "minutes");
        const secs = numberField(values, "seconds");
        const details: Details = {
          seconds:
            mins === null && secs === null
              ? null
              : (mins ?? 0) * 60 + (secs ?? 0),
          topic: optional(field(values, "topic")),
          notes: field(values, "notes"),
          page_from: numberField(values, "page_from"),
          page_to: numberField(values, "page_to"),
        };
        if (timer) return submit({ op: "finish", id: timer.id, details });
        if (record?.revision != null)
          return submit({
            op: "correct",
            id: record.id,
            revision: record.revision,
            details,
            reason: field(values, "reason"),
          });
        return submit({
          op: "log",
          subject,
          date: day,
          start: field(values, "start"),
          task_id: optional(field(values, "task")),
          planned_seconds: minutes(values, "planned"),
          details,
        });
      }}
    >
      {historical && (
        <>
          <div className="form-grid">
            <label>
              Дата
              <input
                type="date"
                required
                max={today}
                value={day}
                onChange={(e) => setDay(e.target.value)}
              />
            </label>
            <label>
              Начало
              <input
                name="start"
                type="time"
                required
                defaultValue={time(Date.now() / 1000)}
              />
            </label>
          </div>
          <TaskOptions day={day} seed={seed} />
          <label>
            Плановое время, мин
            <input name="planned" type="number" min={1} max={maxMinutes} />
          </label>
        </>
      )}
      <div className="form-grid">
        <label>
          Фактические минуты
          <input
            name="minutes"
            type="number"
            min={0}
            max={maxMinutes}
            defaultValue={
              confirmed == null ? undefined : Math.floor(confirmed / 60)
            }
          />
        </label>
        <label>
          Фактические секунды сверх минут
          <input
            name="seconds"
            type="number"
            min={0}
            max={59}
            defaultValue={confirmed == null ? undefined : confirmed % 60}
          />
        </label>
      </div>
      {subject.kind === "learning" ? (
        <label>
          Изученная тема
          <input
            name="topic"
            maxLength={200}
            defaultValue={record?.topic ?? undefined}
          />
        </label>
      ) : (
        <div className="form-grid">
          <label>
            Страница до начала
            <input
              name="page_from"
              type="number"
              min={0}
              max={10000000}
              defaultValue={record?.page_from ?? undefined}
            />
          </label>
          <label>
            Страница после чтения
            <input
              name="page_to"
              type="number"
              min={0}
              max={10000000}
              defaultValue={record?.page_to ?? undefined}
            />
          </label>
        </div>
      )}
      <label>
        {subject.kind === "learning"
          ? "Краткий итог и заметки"
          : "Заметки по прочитанному"}
        <textarea
          name="notes"
          rows={3}
          maxLength={4096}
          defaultValue={record?.notes}
        />
      </label>
      {record && (
        <label>
          Причина исправления
          <input name="reason" maxLength={120} required />
        </label>
      )}
      {timer?.state === "recovery" && (
        <p className="muted">
          Указано время последней сохранённой точки. Проверь длительность перед
          сохранением.
        </p>
      )}
    </FormDialog>
  );
}
