import { useId, useLayoutEffect, useRef, useState } from "react";
import type { CSSProperties } from "react";
import { ArrowLeft, ArrowRight, Check, X } from "lucide-react";
import { Button } from "../components";
import { articles, tour } from "./content";
import { sectionHelp } from "./model";
import type { Section } from "./model";

interface Spotlight {
  left: number;
  top: number;
  width: number;
  height: number;
  above: boolean;
  available: number;
}

export default function Tour({
  index,
  section,
  busy,
  problem,
  onStep,
  onFinish,
  onSkip,
  onClose,
  onHelp,
}: {
  index: number;
  section?: Section;
  busy: boolean;
  problem: string;
  onStep: (index: number) => void;
  onFinish: () => void;
  onSkip: () => void;
  onClose: () => void;
  onHelp: (article: string) => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const labelledBy = useId();
  const [answer, setAnswer] = useState<number>();
  const [spotlight, setSpotlight] = useState<Spotlight>();
  const example = section ? undefined : tour[index];
  const article = articles.find(
    (item) =>
      item.id === (section ? sectionHelp[section].article : example?.article),
  );
  const finalStep = index === tour.length - 1;

  useLayoutEffect(() => {
    const element = dialog.current;
    if (element && !element.open) element.showModal();
    return () => {
      if (element?.open) element.close();
    };
  }, []);
  useLayoutEffect(() => {
    heading.current?.focus();
  }, [index]);
  useLayoutEffect(() => {
    const main = document.querySelector<HTMLElement>("#main-content");
    const update = () => {
      const specific = main?.querySelector(
        `[data-guide-target="${example?.article ?? section ?? ""}"]`,
      );
      const target = specific ?? main?.querySelector("h1");
      const box = target?.getBoundingClientRect();
      if (!box || !box.width || box.bottom < 18 || box.top > innerHeight - 22) {
        setSpotlight(undefined);
        return;
      }
      const left = Math.max(6, box.left - 6);
      const top = Math.max(8, box.top - 6);
      const right = Math.min(innerWidth - 6, box.right + 6);
      const bottom = Math.min(innerHeight - 8, box.bottom + 6);
      const above = top > innerHeight - bottom;
      const available = (above ? top : innerHeight - bottom) - 24;
      if (available < 150) {
        setSpotlight(undefined);
        return;
      }
      const next = {
        left,
        top,
        width: right - left,
        height: bottom - top,
        above,
        available,
      };
      setSpotlight((last) =>
        last &&
        Object.keys(next).every(
          (key) =>
            last[key as keyof Spotlight] === next[key as keyof Spotlight],
        )
          ? last
          : next,
      );
    };
    update();
    const observer = new MutationObserver(update);
    if (main) observer.observe(main, { childList: true, subtree: true });
    window.addEventListener("resize", update);
    main?.addEventListener("scroll", update, { passive: true });
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", update);
      main?.removeEventListener("scroll", update);
    };
  }, [index, section, example?.article]);

  return (
    <dialog
      ref={dialog}
      className={`guide-dialog ${spotlight ? "has-spotlight" : ""}`}
      aria-labelledby={labelledBy}
      onCancel={(event) => {
        event.preventDefault();
        if (!busy) onClose();
      }}
    >
      {spotlight && (
        <div
          className="guide-mask"
          aria-hidden="true"
          style={
            {
              "--guide-left": `${spotlight.left}px`,
              "--guide-top": `${spotlight.top}px`,
              "--guide-width": `${spotlight.width}px`,
              "--guide-height": `${spotlight.height}px`,
            } as CSSProperties
          }
        >
          <div className="guide-shade" />
          <div className="guide-spotlight" />
        </div>
      )}
      <section
        className={`guide-card ${spotlight ? (spotlight.above ? "above" : "below") : ""}`}
        style={spotlight ? { maxHeight: spotlight.available } : undefined}
      >
        <div className="guide-body" key={index}>
          <header className="guide-heading">
            <h2 id={labelledBy} tabIndex={-1} ref={heading}>
              {example?.title ?? article?.title ?? "Этот раздел"}
            </h2>
            <button
              type="button"
              className="icon-button"
              aria-label="Закрыть подсказку"
              disabled={busy}
              onClick={onClose}
            >
              <X size={19} />
            </button>
          </header>
          {!section && (
            <div className="guide-progress">
              <span>
                Шаг {index + 1} из {tour.length}
              </span>
              <progress
                aria-label="Прогресс обучения"
                value={index + 1}
                max={tour.length}
              />
            </div>
          )}
          <p>{article?.summary}</p>
          {section && (
            <ol className="help-steps">
              {article?.steps.slice(0, 2).map((text) => (
                <li key={text}>{text}</li>
              ))}
            </ol>
          )}
          {example && (
            <fieldset className="guide-example">
              <legend>Учебный пример</legend>
              <p>{example.task}</p>
              <div className="support-actions">
                {example.actions.map((choice, option) => (
                  <Button
                    key={choice}
                    aria-pressed={answer === option}
                    onClick={() => setAnswer(option)}
                  >
                    {choice}
                  </Button>
                ))}
              </div>
              {answer !== undefined && (
                <p role="status">
                  {answer === example.answer
                    ? example.success
                    : "Попробуйте другой вариант."}
                </p>
              )}
            </fieldset>
          )}
          {problem && (
            <p role="alert" className="form-error">
              {problem}
            </p>
          )}
        </div>
        <footer className="guide-footer support-actions">
          {section ? (
            <>
              <Button
                variant="ghost"
                disabled={busy || !article}
                onClick={() => article && onHelp(article.id)}
              >
                Открыть инструкцию
              </Button>
              <Button
                variant="primary"
                icon={Check}
                disabled={busy}
                onClick={onFinish}
              >
                Понятно
              </Button>
            </>
          ) : (
            <>
              <Button
                icon={ArrowLeft}
                disabled={busy || index === 0}
                onClick={() => {
                  setAnswer(undefined);
                  onStep(index - 1);
                }}
              >
                Назад
              </Button>
              <Button variant="ghost" disabled={busy} onClick={onSkip}>
                Пропустить
              </Button>
              <Button
                variant="primary"
                icon={finalStep ? Check : ArrowRight}
                disabled={busy}
                onClick={() => {
                  setAnswer(undefined);
                  if (finalStep) onFinish();
                  else onStep(index + 1);
                }}
              >
                {finalStep ? "Завершить обучение" : "Далее"}
              </Button>
            </>
          )}
        </footer>
      </section>
    </dialog>
  );
}
