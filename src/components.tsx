import { useEffect, useId, useRef, useState } from "react";
import type { ButtonHTMLAttributes, ReactNode } from "react";
import type { LucideIcon } from "lucide-react";
import { X, ArrowUpRight, LockKeyhole, MoreHorizontal } from "lucide-react";
export function Button({
  children,
  icon: Icon,
  variant = "secondary",
  className = "",
  ...props
}: ButtonHTMLAttributes<HTMLButtonElement> & {
  icon?: LucideIcon;
  variant?: "primary" | "secondary" | "ghost";
  children?: ReactNode;
}) {
  return (
    <button className={`button ${variant} ${className}`} {...props}>
      {Icon && <Icon size={17} />}
      <span>{children}</span>
    </button>
  );
}
export function Panel({
  children,
  className = "",
  title,
  eyebrow,
  action,
}: {
  children: ReactNode;
  className?: string;
  title?: string;
  eyebrow?: string;
  action?: ReactNode;
}) {
  return (
    <section className={`panel ${className}`}>
      {(title || eyebrow) && (
        <header className="panel-heading">
          <div>
            {eyebrow && <p className="eyebrow">{eyebrow}</p>}
            {title && <h2>{title}</h2>}
          </div>
          {action}
        </header>
      )}
      {children}
    </section>
  );
}
export function Empty({
  icon: Icon,
  title,
  description,
  action,
  compact = false,
}: {
  icon: LucideIcon;
  title: string;
  description: string;
  action?: ReactNode;
  compact?: boolean;
}) {
  return (
    <div className={`empty ${compact ? "compact" : ""}`}>
      <div className="empty-icon">
        <Icon size={25} strokeWidth={1.5} />
      </div>
      <h3>{title}</h3>
      <p>{description}</p>
      {action}
    </div>
  );
}
export function Stage({
  stage,
  children,
}: {
  stage: string;
  children: ReactNode;
}) {
  return (
    <div className="stage">
      <LockKeyhole size={14} />
      <span>
        {children} <strong>Этап {stage}</strong>
      </span>
    </div>
  );
}
export function PageHeader({
  eyebrow,
  title,
  description,
  action,
}: {
  eyebrow: string;
  title: string;
  description: string;
  action?: ReactNode;
}) {
  return (
    <header className="page-heading">
      <div>
        <p className="eyebrow">{eyebrow}</p>
        <h1>{title}</h1>
        <p className="page-description">{description}</p>
      </div>
      {action}
    </header>
  );
}
export function Modal({
  title,
  description,
  children,
  onClose,
  wide = false,
}: {
  title: string;
  description?: string;
  children: ReactNode;
  onClose: () => void;
  wide?: boolean;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const id = useId();
  useEffect(() => {
    ref.current?.showModal();
  }, []);
  return (
    <dialog
      ref={ref}
      className={`modal ${wide ? "wide" : ""}`}
      aria-labelledby={id}
      onCancel={(e) => {
        e.preventDefault();
        onClose();
      }}
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="modal-heading">
        <div>
          <p className="eyebrow">LIFE CONTROL</p>
          <h2 id={id}>{title}</h2>
          {description && <p>{description}</p>}
        </div>
        <button
          className="icon-button"
          aria-label="Закрыть окно"
          onClick={onClose}
        >
          <X size={20} />
        </button>
      </div>
      {children}
    </dialog>
  );
}
export function Progress({
  label,
  value,
}: {
  label: string;
  value: number | null;
}) {
  return (
    <div className="progress-block">
      <div className="row between">
        <span>{label}</span>
        <strong>{value === null ? "—" : `${Math.round(value)}%`}</strong>
      </div>
      <div
        className="progress-track"
        role={value === null ? "img" : "progressbar"}
        aria-label={value === null ? `${label}: нет данных` : label}
        aria-valuenow={value ?? undefined}
        aria-valuemin={value === null ? undefined : 0}
        aria-valuemax={value === null ? undefined : 100}
      >
        <i style={{ width: `${value ?? 0}%` }} />
      </div>
    </div>
  );
}
export function LinkButton({
  children,
  onClick,
}: {
  children: ReactNode;
  onClick: () => void;
}) {
  return (
    <button className="text-button" onClick={onClick}>
      {children}
      <ArrowUpRight size={16} />
    </button>
  );
}
export function ContextMenu({
  label,
  onInspect,
}: {
  label: string;
  onInspect: () => void;
}) {
  const menu = useRef<HTMLDivElement>(null),
    trigger = useRef<HTMLButtonElement>(null),
    id = useId();
  const [open, setOpen] = useState(false),
    [position, setPosition] = useState({ top: 0, left: 0 });
  return (
    <>
      <button
        ref={trigger}
        className="icon-button"
        aria-label={label}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={id}
        onClick={(e) => {
          const r = e.currentTarget.getBoundingClientRect();
          setPosition({
            top: r.bottom + 5,
            left: Math.max(8, Math.min(r.right - 220, window.innerWidth - 228)),
          });
          menu.current?.togglePopover();
        }}
      >
        <MoreHorizontal size={19} />
      </button>
      <div
        ref={menu}
        id={id}
        popover="auto"
        role="menu"
        className="context-menu"
        style={position}
        onToggle={() => {
          const visible = menu.current?.matches(":popover-open") ?? false;
          setOpen(visible);
          if (visible)
            menu.current
              ?.querySelector<HTMLButtonElement>("button:not(:disabled)")
              ?.focus();
        }}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            menu.current?.hidePopover();
            trigger.current?.focus();
          }
          if (e.key === "ArrowDown" || e.key === "ArrowUp") {
            e.preventDefault();
            const items = Array.from(
              menu.current?.querySelectorAll<HTMLButtonElement>(
                "button:not(:disabled)",
              ) ?? [],
            );
            const i = items.indexOf(
              document.activeElement as HTMLButtonElement,
            );
            items[
              (i + (e.key === "ArrowDown" ? 1 : -1) + items.length) %
                items.length
            ]?.focus();
          }
        }}
      >
        <button
          role="menuitem"
          onClick={() => {
            menu.current?.hidePopover();
            onInspect();
          }}
        >
          Посмотреть структуру
        </button>
        <button
          role="menuitem"
          disabled
          title="Редактирование и сохранение — P3"
        >
          Изменить · P3
        </button>
        <button role="menuitem" disabled title="Дублирование — P3">
          Дублировать · P3
        </button>
        <button role="menuitem" disabled title="Удаление — P3">
          Удалить · P3
        </button>
      </div>
    </>
  );
}
