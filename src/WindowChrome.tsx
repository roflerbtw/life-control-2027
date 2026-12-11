import { getCurrentWindow } from "@tauri-apps/api/window";
import { Minus, Square, X } from "lucide-react";
export default function WindowChrome() {
  const window = getCurrentWindow();
  return (
    <>
      <header className="window-chrome" data-tauri-drag-region>
        <span className="window-emblem" aria-hidden="true">
          LC
        </span>
        <span className="window-caption" data-tauri-drag-region>
          LIFE CONTROL <b>2027</b>
          <i />
          <span className="window-caption-detail">Распорядок дня</span>
        </span>
        <div className="window-controls">
          <button
            aria-label="Свернуть приложение"
            onClick={() => void window.minimize()}
          >
            <Minus size={15} />
          </button>
          <button
            aria-label="Развернуть или восстановить окно"
            onClick={() => void window.toggleMaximize()}
          >
            <Square size={12} />
          </button>
          <button
            className="window-close"
            aria-label="Закрыть приложение"
            onClick={() => void window.close()}
          >
            <X size={16} />
          </button>
        </div>
      </header>
      <div
        className="window-resize-grip"
        aria-hidden="true"
        onPointerDown={(e) => {
          if (e.button !== 0) return;
          e.preventDefault();
          e.stopPropagation();
          void window.startResizeDragging("SouthEast");
        }}
      />
    </>
  );
}
