import { lazy, Suspense, useState } from "react";
import {
  ArrowRight,
  BookOpen,
  ChevronRight,
  CircleHelp,
  Search,
} from "lucide-react";
import { Button, Panel } from "../components";
import { articles, questions, searchArticles } from "./content";
import type { Topic } from "./content";
import type { GuideProgress } from "./model";

const About = lazy(() => import("./About"));
const Feedback = lazy(() => import("./Feedback"));
const images = import.meta.glob<string>("./illustrations/*.webp", {
  eager: true,
  import: "default",
  query: "?url",
});
const topics = [...new Set(articles.map((item) => item.topic))];

export default function HelpCenter({
  article,
  guide,
  version,
  sqlite,
  mode,
  onTour,
}: {
  article?: string;
  guide: GuideProgress;
  version: string;
  sqlite: string;
  mode: "premium" | "lite";
  onTour: (restart: boolean) => void;
}) {
  const [tab, setTab] = useState<"guide" | "faq" | "feedback" | "about">(
    "guide",
  );
  const [query, setQuery] = useState("");
  const [topic, setTopic] = useState<Topic>();
  const [selected, setSelected] = useState(article ?? "start");
  const matches = searchArticles(query).filter(
    (item) => !topic || item.topic === topic,
  );
  const current = matches.find((item) => item.id === selected) ?? matches[0];
  const image =
    current?.image && images[`./illustrations/${current.image}.webp`];
  const tabs = [
    ["guide", "Справочник"],
    ["faq", "Частые вопросы"],
    ["feedback", "Обратная связь"],
    ["about", "О приложении"],
  ] as const;

  function showArticle(id: string) {
    setTopic(undefined);
    setQuery("");
    setSelected(id);
    setTab("guide");
  }

  return (
    <div className="support-stack help-center">
      <header className="help-heading">
        <div>
          <h1>Помощь</h1>
          <p>Инструкции и ответы, доступные без интернета.</p>
        </div>
        <div className="support-actions">
          {guide.status === "active" && (
            <Button
              variant="primary"
              icon={ArrowRight}
              onClick={() => onTour(false)}
            >
              Продолжить обучение
            </Button>
          )}
          <Button
            variant={guide.status === "active" ? "secondary" : "primary"}
            icon={BookOpen}
            onClick={() => onTour(true)}
          >
            {guide.status === "new" ? "Пройти обучение" : "Начать заново"}
          </Button>
        </div>
      </header>
      <div className="help-tabs" role="group" aria-label="Разделы помощи">
        {tabs.map(([key, title]) => (
          <button
            key={key}
            type="button"
            className="help-tab"
            aria-current={tab === key ? "page" : undefined}
            onClick={() => setTab(key)}
          >
            {title}
          </button>
        ))}
      </div>
      {tab === "guide" && (
        <>
          <label className="support-field help-search">
            <span>
              <Search size={17} aria-hidden="true" /> Поиск в справочнике
            </span>
            <input
              type="search"
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              placeholder="Например, таймер или SHA-256"
            />
          </label>
          <div
            className="help-topics"
            role="group"
            aria-label="Темы справочника"
          >
            <button
              type="button"
              aria-pressed={!topic}
              onClick={() => setTopic(undefined)}
            >
              Все темы
            </button>
            {topics.map((item) => (
              <button
                key={item}
                type="button"
                aria-pressed={topic === item}
                onClick={() => setTopic(item)}
              >
                {item}
              </button>
            ))}
          </div>
          {current ? (
            <div className="help-layout">
              <div
                className="help-index"
                role="group"
                aria-label="Статьи справочника"
              >
                {matches.map((item) => (
                  <button
                    type="button"
                    key={item.id}
                    aria-current={current.id === item.id ? "page" : undefined}
                    onClick={() => setSelected(item.id)}
                  >
                    {item.title}
                    <ChevronRight size={15} aria-hidden="true" />
                  </button>
                ))}
              </div>
              <Panel
                title={current.title}
                className="support-panel help-article support-stack"
              >
                <p>{current.summary}</p>
                <ol className="help-steps">
                  {current.steps.map((item) => (
                    <li key={item}>{item}</li>
                  ))}
                </ol>
                {current.example && (
                  <p className="support-notice">
                    <CircleHelp size={18} aria-hidden="true" />
                    {current.example}
                  </p>
                )}
                {image && (
                  <details className="support-disclosure">
                    <summary>Показать экран приложения</summary>
                    <img
                      className="help-illustration"
                      src={image}
                      alt={`Экран приложения для инструкции «${current.title}»`}
                      loading="lazy"
                    />
                  </details>
                )}
                {current.related && (
                  <div className="support-actions">
                    {current.related.map((id) => (
                      <Button
                        key={id}
                        variant="ghost"
                        onClick={() => showArticle(id)}
                      >
                        {articles.find((item) => item.id === id)?.title}
                      </Button>
                    ))}
                  </div>
                )}
              </Panel>
            </div>
          ) : (
            <Panel
              title="Ничего не найдено"
              className="support-panel support-stack"
            >
              <p role="status" className="muted">
                Попробуйте другой запрос или выберите все темы.
              </p>
              <Button
                onClick={() => {
                  setQuery("");
                  setTopic(undefined);
                }}
              >
                Сбросить поиск
              </Button>
            </Panel>
          )}
        </>
      )}
      {tab === "faq" && (
        <Panel title="Частые вопросы" className="support-panel support-stack">
          {questions.map(([question, answer]) => (
            <details key={question} className="support-disclosure">
              <summary>{question}</summary>
              <p>{answer}</p>
            </details>
          ))}
          <Button onClick={() => showArticle("troubleshooting")}>
            Решение частых проблем
          </Button>
        </Panel>
      )}
      <Suspense fallback={<p role="status">Открываем раздел…</p>}>
        {tab === "feedback" && (
          <Feedback
            mode={mode}
            openHelp={() => showArticle("troubleshooting")}
          />
        )}
        {tab === "about" && <About version={version} sqlite={sqlite} />}
      </Suspense>
    </div>
  );
}
