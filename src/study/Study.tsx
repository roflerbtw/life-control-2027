import { useEffect, useMemo, useRef, useState } from "react";
import {
  Archive,
  BookOpen,
  Clock3,
  Focus,
  GraduationCap,
  History,
  LibraryBig,
  Pause,
  Pencil,
  Play,
  Plus,
  RotateCcw,
  Square,
  Timer as TimerIcon,
} from "lucide-react";
import {
  Button,
  Empty,
  Modal,
  PageHeader,
  Panel,
  Progress,
} from "../components";
import { FormDialog } from "../planner/forms";
import {
  BookCover,
  BookForm,
  DirectionForm,
  directionIcons,
  SessionForm,
  StartForm,
} from "./forms";
import {
  clockText,
  counted,
  directionStatus,
  duration,
  readingStatus,
  studyCatalog,
  studyChange,
  studyHistory,
  studyTimer,
} from "./model";
import type {
  Book,
  Catalog,
  Command,
  Control,
  Direction,
  HistoryPage,
  Kind,
  Session,
  Subject,
  TaskSeed,
  Timer,
} from "./model";

type Dialog =
  | { kind: "direction"; card?: Direction }
  | { kind: "book"; card?: Book }
  | { kind: "start" | "log"; subject: Subject }
  | { kind: "finish"; timer: Timer }
  | { kind: "correct"; subject: Subject; record: Session }
  | { kind: "delete" | "reread"; subject: Subject; title: string }
  | { kind: "cancel"; timer: Timer };

function TimerFace({
  timer,
  visible,
  controls,
}: {
  timer: Timer;
  visible: boolean;
  controls: boolean;
}) {
  const [stamp, setStamp] = useState<{ timer: Timer; extra: number }>();
  useEffect(() => {
    if (!visible || !controls || timer.state !== "running") return;
    const start = performance.now();
    const handle = window.setInterval(() => {
      setStamp({
        timer,
        extra: Math.min(16, Math.floor((performance.now() - start) / 1000)),
      });
    }, 1000);
    return () => window.clearInterval(handle);
  }, [timer, visible, controls]);
  const extra =
    timer.state === "running" && visible && stamp?.timer === timer
      ? stamp.extra
      : 0;
  const limit = timer.focus
    ? timer.rest
      ? timer.focus.rest_seconds
      : timer.focus.work_seconds
    : timer.planned_seconds;
  const phase = timer.focus
    ? Math.min(timer.phase_seconds + extra, limit ?? Infinity)
    : timer.seconds + extra;
  const elapsed =
    timer.seconds +
    (timer.rest
      ? 0
      : phase - (timer.focus ? timer.phase_seconds : timer.seconds));
  const displayed = timer.focus ? Math.max(0, (limit ?? 0) - phase) : elapsed;
  return (
    <>
      <div className="study-time" aria-label="Время таймера">
        {clockText(displayed)}
      </div>
      <Progress
        label={
          timer.focus
            ? timer.rest
              ? "Интервал отдыха"
              : "Рабочий интервал"
            : "План занятия"
        }
        value={limit ? Math.min(100, (phase / limit) * 100) : null}
      />
      <p className="muted">
        Активное время {duration(elapsed)}
        {timer.planned_seconds !== null && (
          <> · План {duration(timer.planned_seconds)}</>
        )}
      </p>
    </>
  );
}

function TimerControls({
  timer,
  busy,
  onControl,
  onFinish,
  onCancel,
}: {
  timer: Timer;
  busy: boolean;
  onControl: (action: Control) => void;
  onFinish: () => void;
  onCancel: () => void;
}) {
  const phaseLimit =
    timer.focus &&
    (timer.rest ? timer.focus.rest_seconds : timer.focus.work_seconds);
  const phaseDone = phaseLimit && timer.phase_seconds >= phaseLimit;
  return (
    <div className="study-actions">
      {timer.state === "running" ? (
        <Button icon={Pause} disabled={busy} onClick={() => onControl("pause")}>
          Пауза
        </Button>
      ) : (
        !phaseDone && (
          <Button
            icon={Play}
            disabled={busy}
            onClick={() => onControl("resume")}
          >
            Продолжить
          </Button>
        )
      )}
      {timer.focus && (
        <Button
          disabled={busy}
          onClick={() => onControl(timer.rest ? "work" : "rest")}
        >
          {timer.rest ? "К работе" : "К отдыху"}
        </Button>
      )}
      <Button
        variant="primary"
        icon={Square}
        disabled={busy}
        onClick={onFinish}
      >
        Завершить
      </Button>
      <Button variant="ghost" disabled={busy} onClick={onCancel}>
        Отменить таймер
      </Button>
    </div>
  );
}

function StudyHistory({
  subject,
  card,
  version,
  onClose,
  onCorrect,
}: {
  subject: Subject;
  card: Direction | Book;
  version: number;
  onClose: () => void;
  onCorrect: (record: Session) => void;
}) {
  const [offset, setOffset] = useState(0);
  const [history, setHistory] = useState<HistoryPage>();
  const [error, setError] = useState("");
  const [runs, setRuns] = useState<HistoryPage["runs"]>([]);
  useEffect(() => {
    let active = true;
    void studyHistory(subject, offset)
      .then((view) => {
        if (!active) return;
        setError("");
        setHistory(view);
        if (!offset) setRuns(view.runs);
      })
      .catch((cause) => {
        if (active) setError(String(cause));
      });
    return () => {
      active = false;
    };
  }, [subject, offset, version]);
  return (
    <Panel
      className="study-history"
      title={card.title}
      action={<Button onClick={onClose}>Закрыть историю</Button>}
    >
      {"has_cover" in card && <BookCover key={version} book={card} />}
      {card.description && <p>{card.description}</p>}
      {"topics" in card && card.topics && (
        <p className="muted">Темы · {card.topics}</p>
      )}
      {card.notes && <p className="study-note">{card.notes}</p>}
      {runs.length > 1 && (
        <details className="study-runs">
          <summary>Циклы чтения ({runs.length})</summary>
          <ol>
            {runs.map((run, index) => (
              <li key={run.id}>
                Чтение {runs.length - index}
                {run.current ? " · текущее" : ""}
                {run.starts_on && <> · {run.starts_on}</>}
                {run.finished_on && <> — {run.finished_on}</>}
              </li>
            ))}
          </ol>
        </details>
      )}
      <h3>История {subject.kind === "learning" ? "занятий" : "чтения"}</h3>
      {error && (
        <p role="alert" className="error-inline">
          {error}
        </p>
      )}
      {!history && !error && <p role="status">Загружаем историю…</p>}
      {history && !history.entries.length && (
        <p className="muted">Сохранённых записей пока нет.</p>
      )}
      {history && (
        <ol className="study-log">
          {history.entries.map((record, index) => {
            const run = runs.findIndex((item) => item.id === record.run);
            return (
              <li key={`${record.id}-${index}`}>
                <div>
                  <strong>
                    {record.topic ||
                      (record.kind === "reading" ? "Чтение" : "Занятие")}{" "}
                    · {record.day}
                  </strong>
                  <p className="muted">
                    Факт {duration(record.seconds)}
                    {record.planned_seconds !== null && (
                      <> · План {duration(record.planned_seconds)}</>
                    )}
                    {record.page_from !== null && record.page_to !== null && (
                      <>
                        {" "}
                        · стр. {record.page_from}–{record.page_to}
                      </>
                    )}
                    {runs.length > 1 && run >= 0 && (
                      <> · Чтение {runs.length - run}</>
                    )}
                    {record.task && <> · {record.task}</>}
                  </p>
                  {record.notes && <p className="study-note">{record.notes}</p>}
                </div>
                {record.revision !== null && (
                  <Button icon={Pencil} onClick={() => onCorrect(record)}>
                    Исправить
                  </Button>
                )}
              </li>
            );
          })}
        </ol>
      )}
      {(offset > 0 || history?.more) && (
        <div className="study-actions">
          <Button disabled={!offset} onClick={() => setOffset(offset - 40)}>
            Новые записи
          </Button>
          <Button
            disabled={!history?.more}
            onClick={() => setOffset(offset + 40)}
          >
            Ранние записи
          </Button>
        </div>
      )}
    </Panel>
  );
}

export default function Study({
  today,
  zone,
  seed,
  visible,
}: {
  today: string;
  zone: string;
  seed?: TaskSeed;
  visible: boolean;
}) {
  const [catalog, setCatalog] = useState<Catalog>();
  const [tab, setTab] = useState<Kind>(seed?.subject?.kind ?? "learning");
  const [archived, setArchived] = useState(false);
  const [query, setQuery] = useState("");
  const [status, setStatus] = useState("");
  const [sort, setSort] = useState("title");
  const [timer, setTimer] = useState<Timer | null>(null);
  const [dialog, setDialog] = useState<Dialog>();
  const [selected, setSelected] = useState<Subject>();
  const [version, setVersion] = useState(0);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [focus, setFocus] = useState(false);
  const operation = useRef(0);
  const pending = useRef(false);
  useEffect(() => {
    let active = true;
    void studyCatalog()
      .then((value) => {
        if (active) setCatalog(value);
      })
      .catch((cause) => {
        if (active) setError(String(cause));
      });
    return () => {
      active = false;
    };
  }, []);
  const running = timer?.state === "running";
  useEffect(() => {
    if (!visible) return;
    let active = true;
    const refresh = () => {
      if (pending.current) return;
      const read = operation.current;
      void studyTimer()
        .then((value) => {
          if (active && operation.current === read && !pending.current)
            setTimer(value);
        })
        .catch((cause) => {
          if (active) setError(String(cause));
        });
    };
    refresh();
    const heartbeat = running ? window.setInterval(refresh, 15000) : undefined;
    return () => {
      active = false;
      window.clearInterval(heartbeat);
    };
  }, [running, visible]);

  async function submit(command: Command) {
    if (pending.current) throw new Error("Подожди завершения записи.");
    pending.current = true;
    operation.current += 1;
    setBusy(true);
    setError("");
    try {
      const result = await studyChange(command, zone);
      setTimer(result.timer);
      if (command.op === "start" && command.focus) setFocus(true);
      if (command.op !== "start" && command.op !== "control") {
        setVersion((previous) => previous + 1);
        void studyCatalog()
          .then(setCatalog)
          .catch((cause) => setError(String(cause)));
      }
      return result.timer;
    } finally {
      pending.current = false;
      setBusy(false);
    }
  }

  function handle(command: Command) {
    void submit(command).catch((cause) => setError(String(cause)));
  }

  const visibleBooks = useMemo(() => {
    const term = query.trim().toLocaleLowerCase("ru");
    const items = (catalog?.books ?? []).filter(
      (card) =>
        card.archived === archived &&
        (!status || card.status === status) &&
        [card.title, card.author, card.genre].some((value) =>
          value?.toLocaleLowerCase("ru").includes(term),
        ),
    );
    return items.sort((a, b) => {
      if (sort === "author")
        return (
          (a.author ?? "").localeCompare(b.author ?? "", "ru") ||
          a.title.localeCompare(b.title, "ru")
        );
      if (sort === "progress")
        return (
          (b.current_page ?? 0) / (b.pages ?? Infinity) -
          (a.current_page ?? 0) / (a.pages ?? Infinity)
        );
      if (sort === "recent")
        return (b.starts_on ?? "").localeCompare(a.starts_on ?? "");
      return a.title.localeCompare(b.title, "ru");
    });
  }, [catalog, query, status, sort, archived]);
  const activeDirections =
    catalog?.directions.filter((card) => card.archived === archived) ?? [];
  const subjectCard =
    selected?.kind === "learning"
      ? catalog?.directions.find((c) => c.id === selected.id)
      : catalog?.books.find((c) => c.id === selected?.id);
  const close = () => setDialog(undefined);
  const changeTab = (next: Kind) => {
    setTab(next);
    setArchived(false);
    setSelected(undefined);
  };
  const timerControls = timer && (
    <TimerControls
      timer={timer}
      busy={busy}
      onControl={(action) => handle({ op: "control", id: timer.id, action })}
      onCancel={() => {
        setFocus(false);
        setDialog({ kind: "cancel", timer });
      }}
      onFinish={() => {
        setFocus(false);
        if (timer.state !== "running") {
          setDialog({ kind: "finish", timer });
          return;
        }
        void submit({ op: "control", id: timer.id, action: "pause" })
          .then((current) => {
            if (current) setDialog({ kind: "finish", timer: current });
          })
          .catch((cause) => {
            void studyTimer()
              .then((current) => {
                if (current && current.state !== "running") {
                  setTimer(current);
                  setDialog({ kind: "finish", timer: current });
                } else setError(String(cause));
              })
              .catch((failure) => setError(String(failure)));
          });
      }}
    />
  );
  function cardActions(subject: Subject, card: Book | Direction) {
    return (
      <div className="study-actions">
        {!card.archived && (
          <>
            <Button
              icon={Play}
              onClick={() => setDialog({ kind: "start", subject })}
            >
              {subject.kind === "learning" ? "Начать занятие" : "Начать чтение"}
            </Button>
            <Button
              icon={Plus}
              onClick={() => setDialog({ kind: "log", subject })}
            >
              Запись
            </Button>
          </>
        )}
        <Button icon={History} onClick={() => setSelected(subject)}>
          История
        </Button>
        <Button
          icon={Pencil}
          onClick={() =>
            setDialog(
              "author" in card
                ? { kind: "book", card }
                : { kind: "direction", card },
            )
          }
        >
          Изменить
        </Button>
        {"runs" in card &&
          !card.archived &&
          (card.status === "finished" ||
            card.recorded_pages ||
            card.seconds !== null) && (
            <Button
              icon={RotateCcw}
              onClick={() =>
                setDialog({ kind: "reread", subject, title: card.title })
              }
            >
              Читать снова
            </Button>
          )}
        <Button
          icon={Archive}
          onClick={() =>
            handle({ op: "archive", subject, archived: !card.archived })
          }
        >
          {card.archived ? "Восстановить" : "В архив"}
        </Button>
        {card.archived && (
          <Button
            variant="ghost"
            onClick={() =>
              setDialog({ kind: "delete", subject, title: card.title })
            }
          >
            Удалить
          </Button>
        )}
      </div>
    );
  }
  return (
    <div className="study-page">
      <PageHeader
        eyebrow="ЛИЧНОЕ РАЗВИТИЕ"
        title="Обучение и книги"
        description="Занятия, чтение и подтверждённое время."
        action={
          <Button
            variant="primary"
            icon={Plus}
            data-guide-target="study"
            onClick={() =>
              setDialog(
                tab === "learning" ? { kind: "direction" } : { kind: "book" },
              )
            }
          >
            {tab === "learning" ? "Новое направление" : "Новая книга"}
          </Button>
        }
      />
      {error && (
        <p className="error-inline" role="alert">
          {error}
        </p>
      )}
      {seed && (
        <Panel title={seed.title} className="study-task-seed">
          <p className="muted">Расписание · {seed.day}</p>
          {seed.subject && (
            <div className="study-actions">
              <Button
                icon={Play}
                onClick={() =>
                  setDialog({ kind: "start", subject: seed.subject! })
                }
              >
                Запустить для задачи
              </Button>
              <Button
                icon={Plus}
                onClick={() =>
                  setDialog({ kind: "log", subject: seed.subject! })
                }
              >
                Добавить факт для задачи
              </Button>
            </div>
          )}
        </Panel>
      )}
      {timer && (
        <Panel
          title={timer.title}
          className="study-timer"
          action={
            <Button icon={Focus} onClick={() => setFocus(true)}>
              Концентрация
            </Button>
          }
        >
          {timer.state === "recovery" && (
            <p className="study-recovery" role="status">
              Таймер восстановлен. Проверь сохранённое время и продолжи или
              заверши занятие.
            </p>
          )}
          {!focus && (
            <>
              <TimerFace timer={timer} visible={visible} controls={!dialog} />
              {timerControls}
            </>
          )}
        </Panel>
      )}
      <div className="section-tabs study-tabs" aria-label="Разделы обучения">
        <button
          className={tab === "learning" ? "selected" : ""}
          aria-pressed={tab === "learning"}
          onClick={() => changeTab("learning")}
        >
          <GraduationCap size={19} /> Направления
        </button>
        <button
          className={tab === "reading" ? "selected" : ""}
          aria-pressed={tab === "reading"}
          onClick={() => changeTab("reading")}
        >
          <BookOpen size={19} /> Библиотека
        </button>
        <button
          aria-pressed={archived}
          className={archived ? "selected" : ""}
          onClick={() => {
            setArchived(!archived);
            setSelected(undefined);
          }}
        >
          <Archive size={18} /> Архив
        </button>
      </div>
      {selected && subjectCard && (
        <StudyHistory
          key={selected.id}
          subject={selected}
          card={subjectCard}
          version={version}
          onClose={() => setSelected(undefined)}
          onCorrect={(record) =>
            setDialog({ kind: "correct", subject: selected, record })
          }
        />
      )}
      {!catalog && !error && (
        <p role="status">Загружаем направления и книги…</p>
      )}
      {catalog &&
        tab === "learning" &&
        (activeDirections.length ? (
          <div className="study-cards">
            {activeDirections.map((card) => {
              const Icon =
                directionIcons[card.icon as keyof typeof directionIcons] ??
                BookOpen;
              return (
                <Panel key={card.id} className="study-card">
                  <div className="study-card-heading">
                    <span className="metric-icon" style={{ color: card.color }}>
                      <Icon size={22} />
                    </span>
                    <div>
                      <h2>{card.title}</h2>
                      <p className="muted">
                        {directionStatus[card.status]}
                        {card.starts_on && <> · с {card.starts_on}</>}
                      </p>
                    </div>
                  </div>
                  {card.description && (
                    <p className="study-note">{card.description}</p>
                  )}
                  <p className="study-time-summary">
                    <Clock3 size={16} /> {duration(card.seconds)} ·{" "}
                    {counted(card.sessions, ["занятие", "занятия", "занятий"])}
                  </p>
                  {card.target_seconds !== null && (
                    <Progress
                      label={`Цель ${duration(card.target_seconds)}`}
                      value={
                        card.seconds === null
                          ? null
                          : Math.min(
                              100,
                              (card.seconds / card.target_seconds) * 100,
                            )
                      }
                    />
                  )}
                  {cardActions({ kind: "learning", id: card.id }, card)}
                </Panel>
              );
            })}
          </div>
        ) : (
          <Panel>
            <Empty
              icon={GraduationCap}
              title={
                archived
                  ? "Архив направлений пуст"
                  : "Добавь первое направление"
              }
              description={
                archived
                  ? "Архивированные карточки сохраняют историю."
                  : "Поставь цель по времени и сохраняй темы и результаты занятий."
              }
            />
          </Panel>
        ))}
      {catalog && tab === "reading" && (
        <>
          <div className="study-filters">
            <label>
              Поиск
              <input
                type="search"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="Название, автор или жанр"
              />
            </label>
            <label>
              Статус
              <select
                value={status}
                onChange={(e) => setStatus(e.target.value)}
              >
                <option value="">Все статусы</option>
                {Object.entries(readingStatus).map(([key, title]) => (
                  <option key={key} value={key}>
                    {title}
                  </option>
                ))}
              </select>
            </label>
            <label>
              Порядок
              <select value={sort} onChange={(e) => setSort(e.target.value)}>
                <option value="title">По названию</option>
                <option value="author">По автору</option>
                <option value="progress">По прогрессу</option>
                <option value="recent">По дате начала</option>
              </select>
            </label>
          </div>
          {visibleBooks.length ? (
            <div className="study-cards">
              {visibleBooks.map((card) => (
                <Panel key={card.id} className="study-card study-book">
                  <div className="study-card-heading">
                    <span className="metric-icon">
                      <BookOpen size={22} />
                    </span>
                    <div>
                      <h2>{card.title}</h2>
                      <p className="muted">
                        {[card.author, card.genre, readingStatus[card.status]]
                          .filter(Boolean)
                          .join(" · ")}
                      </p>
                    </div>
                  </div>
                  {(card.starts_on || card.finished_on || card.rating) && (
                    <p className="muted">
                      {[
                        card.starts_on,
                        card.finished_on,
                        card.rating && `Оценка ${card.rating}/5`,
                      ]
                        .filter(Boolean)
                        .join(" · ")}
                    </p>
                  )}
                  {card.description && (
                    <p className="study-note">{card.description}</p>
                  )}
                  <p className="study-time-summary">
                    <Clock3 size={16} /> {duration(card.seconds)}
                    {card.runs > 1 && (
                      <>
                        {" "}
                        · {counted(card.runs, ["чтение", "чтения", "чтений"])}
                      </>
                    )}
                  </p>
                  {card.pages ? (
                    <Progress
                      label={`Страница ${card.current_page ?? "—"} из ${card.pages}`}
                      value={
                        card.current_page === null
                          ? null
                          : (card.current_page / card.pages) * 100
                      }
                    />
                  ) : (
                    <p className="muted">
                      {card.current_page !== null
                        ? `Страница ${card.current_page} · всего неизвестно`
                        : "Количество страниц неизвестно"}
                    </p>
                  )}
                  {cardActions({ kind: "reading", id: card.id }, card)}
                </Panel>
              ))}
            </div>
          ) : (
            <Panel>
              <Empty
                icon={LibraryBig}
                title={
                  query || status
                    ? "Книги не найдены"
                    : archived
                      ? "Архив книг пуст"
                      : "Добавь первую книгу"
                }
                description={
                  query || status
                    ? "Измени поиск или фильтр."
                    : "Записывай прочитанные страницы и возвращайся к книгам повторно."
                }
              />
            </Panel>
          )}
        </>
      )}
      {dialog?.kind === "direction" && (
        <DirectionForm card={dialog.card} close={close} submit={submit} />
      )}
      {dialog?.kind === "book" && (
        <BookForm
          card={dialog.card}
          today={today}
          close={close}
          submit={submit}
        />
      )}
      {dialog?.kind === "start" && catalog && (
        <StartForm
          subject={dialog.subject}
          catalog={catalog}
          today={today}
          seed={seed}
          close={close}
          submit={submit}
        />
      )}
      {dialog?.kind === "log" && (
        <SessionForm
          subject={dialog.subject}
          today={today}
          seed={seed}
          close={close}
          submit={submit}
        />
      )}
      {dialog?.kind === "finish" && (
        <SessionForm
          subject={dialog.timer.subject}
          timer={dialog.timer}
          today={today}
          close={close}
          submit={submit}
        />
      )}
      {dialog?.kind === "correct" && (
        <SessionForm
          subject={dialog.subject}
          record={dialog.record}
          today={today}
          close={close}
          submit={submit}
        />
      )}
      {dialog?.kind === "delete" && (
        <FormDialog
          title="Удалить карточку"
          onClose={close}
          submit="Удалить"
          save={() => submit({ op: "delete", subject: dialog.subject })}
        >
          <p>
            Удалить «{dialog.title}»? Карточки с историей или связями можно
            хранить в архиве.
          </p>
        </FormDialog>
      )}
      {dialog?.kind === "reread" && (
        <FormDialog
          title="Начать повторное чтение"
          onClose={close}
          submit="Начать"
          save={() => submit({ op: "reread", id: dialog.subject.id })}
        >
          <p>
            У «{dialog.title}» появится новый цикл чтения. Предыдущие записи
            останутся в истории.
          </p>
        </FormDialog>
      )}
      {dialog?.kind === "cancel" && (
        <FormDialog
          title="Отменить таймер"
          onClose={close}
          submit="Отменить таймер"
          cancel="Назад"
          save={() =>
            submit({ op: "control", id: dialog.timer.id, action: "cancel" })
          }
        >
          <p>Время незавершённого сеанса не попадёт в историю.</p>
        </FormDialog>
      )}
      {focus && timer && !dialog && (
        <Modal
          title={timer.title}
          description={timer.rest ? "Отдых" : "Концентрация"}
          onClose={() => setFocus(false)}
          wide
        >
          <section className="study-focus">
            <TimerIcon size={25} aria-hidden="true" />
            {timer.state === "recovery" && (
              <p role="status">
                Проверь сохранённое время после восстановления.
              </p>
            )}
            <TimerFace timer={timer} visible={visible} controls />
            {timerControls}
          </section>
        </Modal>
      )}
    </div>
  );
}
