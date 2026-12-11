import { useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ClipboardCopy, Download, ShieldCheck } from "lucide-react";
import { Button, Panel } from "../components";
import { basename, choose } from "../data/model";

type Mode = "premium" | "lite";
interface Diagnostic {
  format_version: number;
  app_version: string;
  windows_version: [number, number, number];
  architecture: string;
  performance_mode: "auto" | Mode;
  effective_mode: Mode;
  sqlite_schema: number;
}

const requests = {
  bug: {
    title: "Сообщить об ошибке",
    prompt: "Что вы делали, какой результат ожидали и что произошло?",
  },
  suggestion: {
    title: "Предложить улучшение",
    prompt: "Какую задачу вы хотите упростить и как это должно работать?",
  },
  question: {
    title: "Обратиться за помощью",
    prompt: "Что вы хотите сделать и на каком шаге возник вопрос?",
  },
} as const;

export default function Feedback({
  mode,
  openHelp,
}: {
  mode: Mode;
  openHelp: () => void;
}) {
  const [kind, setKind] = useState<keyof typeof requests>("bug");
  const [description, setDescription] = useState("");
  const [report, setReport] = useState<Diagnostic>();
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const [error, setError] = useState("");
  const preview = useRef<HTMLTextAreaElement>(null);
  const draft = useRef<HTMLTextAreaElement>(null);
  const selected = requests[kind];
  const currentReport = report?.effective_mode === mode ? report : undefined;

  async function run(action: () => Promise<void>) {
    setBusy(true);
    setError("");
    setMessage("");
    try {
      await action();
    } catch (failure) {
      setError(String(failure));
    } finally {
      setBusy(false);
    }
  }

  async function copy(text: string, field: HTMLTextAreaElement | null) {
    try {
      await navigator.clipboard.writeText(text);
      setMessage("Скопировано в буфер обмена.");
    } catch {
      field?.focus();
      field?.select();
      setMessage(
        "Текст выделен. Используйте команду «Копировать» вашего устройства.",
      );
    }
  }

  return (
    <div className="support-stack">
      <Panel
        title="Подготовить обращение"
        className="support-panel support-stack"
      >
        <label className="support-field">
          Тема обращения
          <select
            value={kind}
            onChange={(event) =>
              setKind(event.target.value as keyof typeof requests)
            }
          >
            {Object.entries(requests).map(([key, item]) => (
              <option key={key} value={key}>
                {item.title}
              </option>
            ))}
          </select>
        </label>
        <label className="support-field">
          Текст обращения
          <textarea
            ref={draft}
            rows={5}
            value={description}
            maxLength={4000}
            placeholder={selected.prompt}
            onChange={(event) => setDescription(event.target.value)}
          />
        </label>
        <div className="support-actions">
          <Button
            icon={ClipboardCopy}
            disabled={!description.trim()}
            onClick={() =>
              void copy(
                `${selected.title}\n\n${description.trim()}`,
                draft.current,
              )
            }
          >
            Копировать обращение
          </Button>
          <Button variant="ghost" onClick={openHelp}>
            Открыть решение частых проблем
          </Button>
        </div>
        <p className="muted">
          Контакты проекта, GitHub Issues и сообщество появятся после
          утверждения адресов. Текст остаётся в этом разделе, пока он открыт.
        </p>
      </Panel>
      <Panel
        title="Диагностический отчёт"
        className="support-panel support-stack"
      >
        <p className="support-notice">
          <ShieldCheck size={19} aria-hidden="true" /> Отчёт включает только
          технические сведения. Вы сами выбираете, где его сохранить и кому
          передать.
        </p>
        <div className="support-actions">
          <Button
            variant="primary"
            disabled={busy}
            onClick={() =>
              void run(async () => {
                setReport(undefined);
                setReport(
                  await invoke<Diagnostic>("support_diagnostics", {
                    effectiveMode: mode,
                  }),
                );
              })
            }
          >
            Предпросмотр диагностики
          </Button>
        </div>
        {currentReport && (
          <>
            <label className="support-field">
              Содержимое отчёта
              <textarea
                ref={preview}
                className="support-pre"
                readOnly
                rows={13}
                value={JSON.stringify(currentReport, null, 2)}
              />
            </label>
            <div className="support-actions">
              <Button
                icon={ClipboardCopy}
                onClick={() =>
                  void copy(
                    JSON.stringify(currentReport, null, 2),
                    preview.current,
                  )
                }
              >
                Копировать отчёт
              </Button>
              <Button
                icon={Download}
                disabled={busy}
                onClick={() =>
                  void run(async () => {
                    const folder = await choose(false);
                    if (!folder) return;
                    const path = await invoke<string>("support_export", {
                      folder,
                      preview: currentReport,
                    });
                    setMessage(`Сохранено в файл ${basename(path)}`);
                  })
                }
              >
                Сохранить JSON
              </Button>
            </div>
          </>
        )}
        {message && <p role="status">{message}</p>}
        {error && (
          <p role="alert" className="form-error">
            {error}
          </p>
        )}
      </Panel>
    </div>
  );
}
