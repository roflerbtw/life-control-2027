import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { flushSync } from "react-dom";
import type { ChangeEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  ArrowRight,
  ArrowUpRight,
  BookOpen,
  CalendarDays,
  ChartNoAxesCombined,
  Check,
  ChevronRight,
  Flag,
  FolderPlus,
  HelpCircle,
  History,
  LayoutDashboard,
  LockKeyhole,
  Menu,
  Moon,
  Settings2,
  ShieldCheck,
  SlidersHorizontal,
  Sparkles,
  Sun,
  Target,
  Upload,
  X,
} from "lucide-react";
import type { LucideIcon } from "lucide-react";
import {
  Button,
  Modal,
  PageHeader,
  Panel,
} from "./components";
import type { AppData, PerformanceMode, Route, Theme } from "./types";
import type { TaskSeed } from "./study/model";
import { systemTarget } from "./system/model";
import { resetSection } from "./data/model";
import { initialGuide, sectionHelp, sections, tourRoutes } from "./help/model";
import type { GuideAction, GuideProgress, Section } from "./help/model";
import type { Target as DesktopTarget } from "./system/model";
import { useCalendarDate } from "./useCalendarDate";
import { stopThemeTransition, transitionTheme } from "./themeTransition";
const Builder = lazy(() => import("./planner/Builder"));
const Today = lazy(() => import("./planner/Today"));
const Goals = lazy(() => import("./planner/Goals"));
const HistoryCalendar = lazy(() => import("./history/History"));
const Statistics = lazy(() => import("./analytics/Statistics"));
const Marathons = lazy(() => import("./analytics/Marathons"));
const Study = lazy(() => import("./study/Study"));
const SystemSettings = lazy(() => import("./system/SystemSettings"));
const ActivitySettings = lazy(() => import("./activity/ActivitySettings"));
const BackupSettings = lazy(() => import("./data/BackupSettings"));
const DataSettings = lazy(() => import("./data/DataSettings"));
const HelpCenter = lazy(() => import("./help/HelpCenter"));
const About = lazy(() => import("./help/About"));
const Tour = lazy(() => import("./help/Tour"));

const navigation: { id: Route; title: string; icon: LucideIcon }[] = [
  { id: "day", title: "Мой день", icon: LayoutDashboard },
  { id: "builder", title: "Конструктор", icon: SlidersHorizontal },
  { id: "history", title: "История", icon: History },
  { id: "statistics", title: "Статистика", icon: ChartNoAxesCombined },
  { id: "marathons", title: "Марафоны", icon: Flag },
  { id: "learning", title: "Обучение и книги", icon: BookOpen },
  { id: "goals", title: "Привычки и цели", icon: Target },
  { id: "settings", title: "Настройки", icon: Settings2 },
];
function resolvePerformance(mode: PerformanceMode) {
  if (mode !== "auto") return mode;
  const memory = (navigator as Navigator & { deviceMemory?: number })
    .deviceMemory;
  return navigator.hardwareConcurrency > 2 &&
    memory !== undefined &&
    memory > 4 &&
    CSS.supports("backdrop-filter", "blur(1px)")
    ? "premium"
    : "lite";
}

export default function App() {
  const [data, setData] = useState<AppData | null>(null),
    [error, setError] = useState(""),
    [route, setRoute] = useState<Route>("day");
  const [mobileMenu, setMobileMenu] = useState(false),
    [visible, setVisible] = useState(!document.hidden),
    [notice, setNotice] = useState("");
  const [narrow, setNarrow] = useState(
    () => window.matchMedia("(max-width: 850px)").matches,
  );
  const menuWasOpen = useRef(false);
  const menuRoute = useRef<Route>(route);
  const [importOpen, setImportOpen] = useState(false),
    [newScheduleOnEntry, setNewScheduleOnEntry] = useState(false),
    [plannerRevision, setPlannerRevision] = useState(0);
  const [helpArticle, setHelpArticle] = useState<string>();
  const [tourView, setTourView] = useState<"all" | Section>();
  const [guideBusy, setGuideBusy] = useState(false);
  const [guideError, setGuideError] = useState("");
  const guidePending = useRef(false);
  const guide = data?.guide ?? initialGuide;
  const [busy, setBusy] = useState(false),
    [themeBusy, setThemeBusy] = useState(false);
  const now = useCalendarDate(visible);
  const lastCalendar = useRef<typeof now>(null);
  const [historyRevision, setHistoryRevision] = useState(0);
  useEffect(() => {
    if (!data?.onboarding || !visible || tourView === "all") return;
    const previous = lastCalendar.current;
    lastCalendar.current = now;
    if (
      !previous ||
      (previous.day === now.day && previous.zone === now.zone) ||
      route === "day"
    )
      return;
    void invoke("history_change", {
      command: { op: "rollover" },
      timezone: now.zone,
    })
      .then(() => setHistoryRevision((current) => current + 1))
      .catch((reason) => setError(String(reason)));
  }, [data?.onboarding, now, visible, route, tourView]);
  const performanceMode = resolvePerformance(data?.performance_mode ?? "auto");
  const gameMode = data?.game_mode ?? false;
  const startupMarked = useRef(false);
  const restoredRoute = useRef(false);
  useLayoutEffect(() => {
    if (data && !data.onboarding && !startupMarked.current) {
      startupMarked.current = true;
      performance.mark("life-control:ui-ready");
    }
  }, [data]);
  const refresh = useCallback(async () => {
    try {
      const next = await invoke<AppData>("get_app_state");
      if (!restoredRoute.current && next.onboarding) {
        restoredRoute.current = true;
        if (next.window_route === "help" || navigation.some(item=>item.id===next.window_route)) setRoute(next.window_route);
      }
      setData(next);
      setError("");
    } catch (e) {
      setError(String(e));
    }
  }, []);
  // Start the local state request before the first paint and before passive UI effects.
  useLayoutEffect(() => {
    void refresh();
  }, [refresh]);
  useEffect(() => {
    const query = window.matchMedia("(max-width: 850px)");
    const changed = () => {
      setNarrow(query.matches);
      if (!query.matches) setMobileMenu(false);
    };
    query.addEventListener("change", changed);
    return () => query.removeEventListener("change", changed);
  }, []);
  useEffect(() => {
    if (mobileMenu) {
      menuRoute.current = route;
      document
        .querySelector<HTMLElement>('#primary-sidebar [aria-current="page"]')
        ?.focus();
    } else if (menuWasOpen.current) {
      document
        .querySelector<HTMLElement>(
          menuRoute.current === route ? ".mobile-nav" : "#main-content",
        )
        ?.focus();
    }
    menuWasOpen.current = mobileMenu;
  }, [mobileMenu, route]);
  useEffect(() => {
    let off: (() => void) | undefined;
    let gone = false;
    listen<boolean>("app-visibility", (e) => {
      setVisible(e.payload && !document.hidden);
    })
      .then((fn) => {
        if (gone) fn();
        else off = fn;
      })
      .catch(() => {});
    const change = () => setVisible(!document.hidden);
    document.addEventListener("visibilitychange", change);
    return () => {
      gone = true;
      off?.();
      document.removeEventListener("visibilitychange", change);
    };
  }, []);
  useLayoutEffect(() => {
    document.documentElement.dataset.theme = data?.theme ?? "dark";
    document.documentElement.dataset.motion = data?.reduced_motion
      ? "reduced"
      : "full";
    document.documentElement.dataset.visible = String(visible);
    document.documentElement.dataset.performance = performanceMode;
    document.documentElement.dataset.game = String(gameMode);
    if (!visible || data?.reduced_motion || performanceMode === "lite" || gameMode) {
      stopThemeTransition();
    }
  }, [data?.theme, data?.reduced_motion, visible, performanceMode,gameMode]);
  useEffect(() => {
    const preference = window.matchMedia("(prefers-reduced-motion: reduce)");
    const changed = () => {
      if (preference.matches) stopThemeTransition();
    };
    preference.addEventListener("change", changed);
    return () => preference.removeEventListener("change", changed);
  }, []);
  const [studySeed, setStudySeed] = useState<TaskSeed>();
  const [desktopTarget,setDesktopTarget]=useState<DesktopTarget>();
  const [activitySettings, setActivitySettings] = useState(false);
  const go = useCallback((next: Route) => {
    setDesktopTarget(undefined);
    setActivitySettings(false);
    setStudySeed(undefined);
    setRoute(next);
    setNewScheduleOnEntry(false);
    setMobileMenu(false);
    void invoke("system_route",{route:next}).catch(()=>{});
    document.querySelector<HTMLElement>("#main-content")?.focus();
  }, []);
  function openHelp(article?: string) {
    setHelpArticle(article);
    go("help");
  }
  async function guideOperation(operation: () => Promise<void>) {
    if (guidePending.current) return;
    guidePending.current = true;
    setGuideBusy(true);
    setGuideError("");
    try { await operation(); }
    catch (failure) { setGuideError(String(failure)); }
    finally { guidePending.current = false; setGuideBusy(false); }
  }
  async function saveGuide(action: GuideAction) {
    const updated = await invoke<GuideProgress>("guide_change", { action });
    setData((current) => current && { ...current, guide: updated });
    return updated;
  }
  function startGuide(restart: boolean) {
    void guideOperation(async () => {
      const progress = restart || guide.status !== "active" ? await saveGuide({ op: "start" }) : guide;
      restoredRoute.current = true;
      go(tourRoutes[progress.step] ?? "builder");
      setTourView("all");
      if (!data?.onboarding) {
        await invoke("complete_onboarding");
        await refresh();
      }
    });
  }
  function closeGuide() {
    setTourView(undefined);
    setGuideError("");
    requestAnimationFrame(() => document.getElementById("main-content")?.focus());
  }
  function finishGuide(skip: boolean) {
    void guideOperation(async () => {
      if (tourView === "all") await saveGuide({ op: skip ? "skip" : "complete" });
      else if (tourView) await saveGuide({ op: "seen", section: tourView });
      closeGuide();
    });
  }
  useEffect(()=>{
    if(!data?.onboarding)return;
    let active=true;
    const handle=()=>{
      void systemTarget().then(target=>{
        if(active && target){
          go(target.route);
          setDesktopTarget(target);
        }
      }).catch(()=>{});
    };
    const opening=listen("system-open",handle);
    const settings=listen<boolean>("desktop-game-mode",event=>{
      setData(current=>current ? {...current,game_mode:event.payload}:current);
    });
    const failures=listen<string>("system-error",event=>setError(event.payload));
    handle();
    return ()=>{
      active=false;
      for(const listener of [opening,settings,failures])void listener.then(off=>off()).catch(()=>{});
    };
  },[data?.onboarding,go]);
  useEffect(() => {
    document.querySelector<HTMLElement>("#main-content")?.focus();
  }, [route]);
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape" && mobileMenu) {
        setMobileMenu(false);
      }
      if (!tourView && e.altKey && /^[1-8]$/.test(e.key)) {
        e.preventDefault();
        go(navigation[Number(e.key) - 1].id);
      }
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [go, mobileMenu, tourView]);
  useEffect(() => {
    if (!notice) return;
    const id = window.setTimeout(() => setNotice(""), 4500);
    return () => window.clearTimeout(id);
  }, [notice]);
  async function preferences(
    theme: Theme,
    reduced_motion = data?.reduced_motion ?? false,
    performance_mode = data?.performance_mode ?? "auto",
  ) {
    if (!data || themeBusy) return;
    setThemeBusy(true);
    try {
      await invoke("save_preferences", {
        preferences: { theme, reduced_motion, performance_mode },
      });
      await transitionTheme(
        () => {
          flushSync(() =>
            setData((current) =>
              current
                ? { ...current, theme, reduced_motion, performance_mode }
                : current,
            ),
          );
          document.documentElement.dataset.theme = theme;
        },
        data.theme !== theme &&
          performanceMode === "premium" &&
          resolvePerformance(performance_mode) === "premium" &&
          visible &&
          !gameMode &&
          !reduced_motion &&
          !window.matchMedia("(prefers-reduced-motion: reduce)").matches,
      );
    } catch (e) {
      setError(String(e));
    } finally {
      setThemeBusy(false);
    }
  }
  async function start(mode: "empty" | "builder") {
    setBusy(true);
    try {
      await invoke("complete_onboarding");
      await refresh();
      if (mode === "builder") {
        go("builder");
        setNewScheduleOnEntry(true);
      }
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  async function imported(input: string) {
    setBusy(true);
    try {
      await invoke("import_template", { input });
      await invoke("complete_onboarding");
      await refresh();
      setImportOpen(false);
      go("builder");
      setPlannerRevision((revision) => revision + 1);
      setNotice("Шаблон импортирован. История выполнения не создавалась.");
    } catch (e) {
      throw new Error(String(e), { cause: e });
    } finally {
      setBusy(false);
    }
  }
  const importModal = importOpen && (
    <ImportModal
      onClose={() => setImportOpen(false)}
      onImport={imported}
      busy={busy}
    />
  );
  if (!data)
    return (
      <div className="startup">
        <div className="brand-mark">
          L<span>C</span>
        </div>
        <h1>
          LIFE CONTROL <em>2027</em>
        </h1>
        {error ? (
          <>
            <p role="alert">Не удалось открыть локальные данные: {error}</p>
            <Button onClick={() => void refresh()}>
              Повторить подключение
            </Button>
          </>
        ) : (
          <p role="status">Открываем ваше пространство…</p>
        )}
      </div>
    );
  if (!data.onboarding)
    return (
      <div className="welcome">
        <div className="welcome-bar">
          <Brand />
          <ThemeToggle
            theme={data.theme}
            onChange={(t) => void preferences(t)}
            disabled={themeBusy}
          />
        </div>
        <main className="welcome-body">
          <div className="welcome-art" aria-hidden="true">
            <div className="orbit orbit-a" />
            <div className="orbit orbit-b" />
            <div className="art-tile tile-a">
              <CalendarDays size={30} />
              <span>Ваш ритм</span>
            </div>
            <div className="art-center">
              <Sparkles size={44} strokeWidth={1.2} />
            </div>
            <div className="art-tile tile-b">
              <Target size={23} />
              <span>Ваши цели</span>
            </div>
            <div className="art-dot dot-a" />
            <div className="art-dot dot-b" />
          </div>
          <div className="welcome-copy">
            <span className="pill">
              <Sparkles size={13} /> Пространство для осознанного дня
            </span>
            <h1>
              Ваша жизнь.
              <br />
              <span>Ваш ритм.</span>
            </h1>
            <p>
              Соберите день, в котором есть место важному.
              <br />
              Планы, привычки и маленькие шаги — в одном спокойном пространстве.
            </p>
            <div className="welcome-choices">
              <button
                className="welcome-option featured"
                disabled={busy || guideBusy}
                onClick={() => void start("builder")}
              >
                <span className="option-icon">
                  <FolderPlus size={23} />
                </span>
                <span>
                  <strong>Создать своё расписание</strong>
                  <small>Начните с чистого листа и своего ритма</small>
                </span>
                <ArrowUpRight size={20} />
              </button>
              <button
                className="welcome-option"
                disabled={busy || guideBusy}
                onClick={() => setImportOpen(true)}
              >
                <span className="option-icon">
                  <Upload size={23} />
                </span>
                <span>
                  <strong>Импортировать шаблон</strong>
                  <small>Откройте готовое расписание из JSON</small>
                </span>
                <ArrowUpRight size={20} />
              </button>
            </div>
            <div className="support-actions welcome-secondary-actions">
              <Button icon={BookOpen} disabled={busy || guideBusy} onClick={() => startGuide(true)}>Пройти обучение</Button>
              <button
                className="text-button start-empty"
                disabled={busy || guideBusy}
                onClick={() => void start("empty")}
              >
                Начать с пустого профиля <ArrowRight size={16} />
              </button>
            </div>
            <div className="privacy-line">
              <ShieldCheck size={16} />
              <span>Без аккаунта. Без облака. Только на вашем устройстве.</span>
            </div>
            {error && (
              <p role="alert" className="error-inline">
                {error}
              </p>
            )}
            {guideError && <p role="alert" className="error-inline">{guideError}</p>}
          </div>
        </main>
        <footer className="welcome-footer">
          <span>РАСПОРЯДОК ДНЯ</span>
          <span>Маленькие шаги. Большие перемены.</span>
          <span>Версия {data.app_version}</span>
        </footer>
        {importModal}
      </div>
    );
  const section = route === "help" ? undefined : route;
  const unseen = section && !(guide.seen & (1 << sections.indexOf(section)));
  const sectionTip = section && !tourView && (
    <div className="section-help">
      {unseen && <p>{sectionHelp[section].hint}</p>}
      <div className="support-actions">
        <Button variant="ghost" icon={HelpCircle} disabled={guideBusy} onClick={() => setTourView(section)}>
          {unseen ? "Как работает раздел" : "Подсказка по разделу"}
        </Button>
        {unseen && <Button variant="ghost" disabled={guideBusy} onClick={() => void guideOperation(async () => { await saveGuide({ op: "seen", section }); })}>Понятно</Button>}
      </div>
    </div>
  );
  return (
    <div className="app-shell">
      <a
        className="skip-link"
        href="#main-content"
        tabIndex={mobileMenu ? -1 : 0}
      >
        Перейти к содержимому
      </a>
      <aside
        id="primary-sidebar"
        className={`sidebar ${mobileMenu ? "open" : ""}`}
        inert={narrow && !mobileMenu}
      >
        <Brand />
        <p className="nav-caption">ВАШЕ ПРОСТРАНСТВО</p>
        <nav aria-label="Основные разделы">
          {navigation.map(({ id, title, icon: Icon }, i) => (
            <button
              key={id}
              className={`nav-item ${route === id ? "active" : ""}`}
              aria-current={route === id ? "page" : undefined}
              title={`Alt + ${i + 1}`}
              onClick={() => go(id)}
            >
              <Icon size={19} strokeWidth={1.7} />
              <span>{title}</span>
              {route === id && <i />}
            </button>
          ))}
        </nav>
        <div className="sidebar-bottom">
          <div className="local-card">
            <div className="local-icon">
              <ShieldCheck size={19} />
            </div>
            <div>
              <strong>Только ваше</strong>
              <p>Данные хранятся локально</p>
            </div>
            <span className="status-dot" />
          </div>
          <div className="sidebar-tools">
            <ThemeToggle
              theme={data.theme}
              onChange={(t) => void preferences(t)}
              disabled={themeBusy}
            />
          </div>
          <p className="version">
            LIFE CONTROL 2027 <span>v{data.app_version}</span>
          </p>
        </div>
      </aside>
      {mobileMenu && (
        <button
          className="sidebar-scrim"
          aria-label="Закрыть меню"
          onClick={() => setMobileMenu(false)}
        />
      )}
      <div className="workspace" inert={narrow && mobileMenu}>
        <header className="topbar">
          <div className="row">
            <button
              className="icon-button mobile-nav"
              aria-label="Открыть меню"
              aria-expanded={mobileMenu}
              aria-controls="primary-sidebar"
              onClick={() => setMobileMenu(!mobileMenu)}
            >
              <Menu size={21} />
            </button>
            <span className="breadcrumb">
              Моё пространство <ChevronRight size={13} />
              <strong>{route === "help" ? "Помощь" : navigation.find((n) => n.id === route)?.title}</strong>
            </span>
          </div>
          <div className="topbar-right">
            <button type="button" className="icon-button support-entry" aria-label="Помощь" title="Помощь" aria-current={route === "help" ? "page" : undefined} onClick={() => openHelp()}>
              <HelpCircle size={20} />
            </button>
            <span className="local-badge">
              <span className="status-dot" /> На этом устройстве
            </span>
            <span className="topbar-date">
              <CalendarDays size={15} />
              {new Date(now.day + "T12:00Z").toLocaleDateString("ru-RU", {
                timeZone: "UTC",
                day: "numeric",
                month: "long",
              })}
            </span>
            <span className="avatar" aria-label="Личный профиль">
              Я
            </span>
          </div>
        </header>
        <main
          key={route}
          id="main-content"
          className="main-content"
          tabIndex={-1}
        >
          {error && (
            <div className="error-banner" role="alert">
              <span>Не удалось выполнить действие: {error}</span>
              <button
                aria-label="Закрыть сообщение"
                onClick={() => setError("")}
              >
                <X size={17} />
              </button>
            </div>
          )}
          {guideError && !tourView && <p role="alert" className="form-error">{guideError}</p>}
          {unseen && sectionTip}
          <Suspense fallback={<p role="status">Загружаем раздел…</p>}>
            {route !== "day" && <SectionReady />}
            {route === "help" && <HelpCenter key={helpArticle ?? "help"} article={helpArticle} guide={guide} version={data.app_version} sqlite={data.sqlite_version} mode={performanceMode} onTour={startGuide} />}
            {route === "day" && (
              <Today
                date={now.day}
                zone={now.zone}
                onHistory={() => go("history")}
                visible={visible}
                lite={performanceMode === "lite" || gameMode}
                preview={tourView === "all"}
                onBuilder={() => go("builder")}
                onGoals={() => go("goals")}
                onStudy={(seed) => { go("learning"); setStudySeed(seed); }}
                desktopTarget={desktopTarget}
              />
            )}
            {route === "builder" && (
              <Builder
                revision={plannerRevision}
                fromWelcome={newScheduleOnEntry}
                onImport={() => setImportOpen(true)}
              />
            )}
            {route === "goals" && <Goals onToday={() => go("day")} />}
            {route === "history" && (
              <HistoryCalendar
                today={now.day}
                revision={historyRevision}
                onToday={() => go("day")}
              />
            )}
            {route === "statistics" && (
              <Statistics today={now.day} zone={now.zone} onActivitySettings={() => {
                go("settings");
                setActivitySettings(true);
              }} />
            )}
            {route === "marathons" && (
              <Marathons today={now.day} zone={now.zone} />
            )}
            {route === "learning" && <Study today={now.day} zone={now.zone} visible={visible} seed={studySeed} />}
          </Suspense>
          {route === "settings" && (
            <Settings
              data={data}
              onPreferences={(theme, motion, mode) =>
                void preferences(theme, motion, mode)
              }
              activeMode={performanceMode}
              themeBusy={themeBusy}
              onImport={() => setImportOpen(true)}
              showNotifications={desktopTarget?.route==="settings"}
              showActivity={activitySettings}
            />
          )}
          {!unseen && sectionTip}
          <footer className="page-footer">
            <span>
              <LockKeyhole size={12} /> Ваши данные остаются на вашем устройстве
            </span>
            <span>В своём ритме.</span>
          </footer>
        </main>
      </div>
      {importModal}
      {tourView && (
        <Suspense fallback={null}>
          <Tour index={tourView === "all" ? guide.step : 0} section={tourView === "all" ? undefined : tourView} busy={guideBusy} problem={guideError}
            onStep={(index) => void guideOperation(async () => { await saveGuide({ op: "step", index }); go(tourRoutes[index]); })}
            onFinish={() => finishGuide(false)} onSkip={() => finishGuide(true)} onClose={closeGuide}
            onHelp={(article) => void guideOperation(async () => {
              if (tourView !== "all") await saveGuide({ op: "seen", section: tourView });
              closeGuide();
              openHelp(article);
            })} />
        </Suspense>
      )}
      {notice && (
        <div className="toast" role="status">
          <Check size={18} />
          {notice}
        </div>
      )}
    </div>
  );
}
function Brand() {
  return (
    <div className="brand">
      <div className="brand-mark">
        L<span>C</span>
      </div>
      <div>
        <strong>LIFE CONTROL</strong>
        <span>
          2027 <i /> РАСПОРЯДОК ДНЯ
        </span>
      </div>
    </div>
  );
}
function ThemeToggle({
  theme,
  onChange,
  disabled,
}: {
  theme: Theme;
  onChange: (t: Theme) => void;
  disabled: boolean;
}) {
  return (
    <div className="theme-toggle" aria-label="Тема оформления">
      <button
        className={theme === "light" ? "selected" : ""}
        aria-label="Светлая тема"
        aria-pressed={theme === "light"}
        disabled={disabled}
        onClick={() => onChange("light")}
      >
        <Sun size={16} />
      </button>
      <button
        className={theme === "dark" ? "selected" : ""}
        aria-label="Тёмная тема"
        aria-pressed={theme === "dark"}
        disabled={disabled}
        onClick={() => onChange("dark")}
      >
        <Moon size={16} />
      </button>
    </div>
  );
}
function SectionReady(){
  useLayoutEffect(()=>{
    if(!performance.getEntriesByName("life-control:ui-ready").length) performance.mark("life-control:ui-ready");
  },[]);
  return null;
}

const settingsSections = [
  {key:"appearance",title:"Внешний вид",words:"тема тёмная светлая шрифт анимации движение производительность auto premium lite"},
  {key:"notifications",title:"Напоминания",words:"уведомления звук тихий режим игровой режим трей автозапуск окно"},
  {key:"activity",title:"Активность",words:"мониторинг игры приложения бездействие исключения категории"},
  {key:"backups",title:"Резервные копии",words:"копия восстановление backup sha256 архив срок папка ротация"},
  {key:"data",title:"Локальные данные",words:"sqlite база размер расположение экспорт csv json шаблоны импорт удаление сброс"},
  {key:"about",title:"О приложении",words:"версия лицензия mit"},
] as const;

function Settings({
  data,
  onPreferences,
  activeMode,
  themeBusy,
  onImport,
  showNotifications,
  showActivity,
}: {
  data: AppData;
  onPreferences: (
    theme: Theme,
    motion: boolean,
    mode?: PerformanceMode,
  ) => void;
  activeMode: "premium" | "lite";
  themeBusy: boolean;
  onImport: () => void;
  showNotifications:boolean;
  showActivity: boolean;
}) {
  const [tab, setTab] = useState(showNotifications ? "notifications" : showActivity ? "activity" : "appearance");
  const [query,setQuery]=useState("");
  const [confirmReset,setConfirmReset]=useState(false);
  const [resetBusy,setResetBusy]=useState(false);
  const [resetError,setResetError]=useState("");
  const [resetMessage,setResetMessage]=useState("");
  const [revision,setRevision]=useState(0);
  useEffect(()=>{if(showNotifications)setTab("notifications");},[showNotifications]);
  useEffect(() => { if (showActivity) setTab("activity"); }, [showActivity]);
  const terms=query.trim().toLocaleLowerCase().split(/\s+/).filter(Boolean);
  const matches=settingsSections.filter(({title,words})=>terms.every((term)=>(title+" "+words).toLocaleLowerCase().includes(term)));
  const canReset=["appearance","notifications","activity","backups"].includes(tab);
  async function resetCurrent(){
    setResetBusy(true);setResetError("");setResetMessage("");
    try {
      if(tab==="appearance")onPreferences("dark",false,"auto");
      else await resetSection(tab);
      setRevision((value)=>value+1);setConfirmReset(false);setResetMessage("Настройки раздела сброшены");
    }catch(cause){setResetError(String(cause));}
    finally{setResetBusy(false);}
  }
  return (
    <>
      <PageHeader
        eyebrow="ПРОСТРАНСТВО ПОД ВАС"
        title="Всё — в вашем ритме"
        description="Внешний вид, системные функции и локальные данные."
      />
      <label className="settings-search">Поиск по настройкам
        <input type="search" value={query} onChange={(event)=>setQuery(event.target.value)} placeholder="Например, автозапуск или резервные копии"/>
      </label>
      <div className="settings-layout">
        <div className="settings-tabs">
          {matches.map(({key,title}) => (
            <button
              className={tab === key ? "selected" : ""}
              key={key}
              onClick={() => {setTab(key);setResetMessage("");}}
              aria-current={tab===key?"page":undefined}
              data-guide-target={key === "backups" ? "backup" : undefined}
            >
              {title}
              <ChevronRight size={16} />
            </button>
          ))}
          {matches.length===0&&<p role="status" className="muted">По запросу разделы не найдены.</p>}
        </div>
        <div className="settings-content">
          {tab === "appearance" && (
            <Panel title="Внешний вид">
              <p className="muted">Выберите настроение вашего пространства.</p>
              <div className="theme-cards">
                {(["dark", "light"] as Theme[]).map((t) => (
                  <button
                    key={t}
                    className={`theme-card ${t} ${data.theme === t ? "chosen" : ""}`}
                    disabled={themeBusy}
                    onClick={() => onPreferences(t, data.reduced_motion)}
                  >
                    <div className="theme-preview">
                      <i />
                      <div>
                        <b />
                        <b />
                        <b />
                      </div>
                    </div>
                    <span>
                      {t === "dark" ? <Moon size={16} /> : <Sun size={16} />}{" "}
                      {t === "dark" ? "Тёмная глубина" : "Светлая лаванда"}
                      {data.theme === t && <Check size={17} />}
                    </span>
                  </button>
                ))}
              </div>
              <div className="setting-row">
                <div>
                  <label htmlFor="performance-mode">
                    <strong>Режим производительности</strong>
                  </label>
                  {data.performance_mode === "auto" && (
                    <p>Активен {activeMode === "lite" ? "LITE" : "PREMIUM"}</p>
                  )}
                </div>
                <select
                  id="performance-mode"
                  value={data.performance_mode}
                  disabled={themeBusy}
                  onChange={(event) =>
                    onPreferences(
                      data.theme,
                      data.reduced_motion,
                      event.target.value as PerformanceMode,
                    )
                  }
                >
                  <option value="auto">AUTO</option>
                  <option value="premium">PREMIUM</option>
                  <option value="lite">LITE</option>
                </select>
              </div>
              <div className="setting-row">
                <div>
                  <strong>Уменьшить движение</strong>
                  <p>Отключить декоративные переходы и анимации</p>
                </div>
                <button
                  role="switch"
                  aria-checked={data.reduced_motion}
                  aria-label="Уменьшить движение"
                  className={`switch ${data.reduced_motion ? "checked" : ""}`}
                  disabled={themeBusy}
                  onClick={() =>
                    onPreferences(data.theme, !data.reduced_motion)
                  }
                >
                  <i />
                </button>
              </div>
              <div className="saved-note">
                <Check size={15} /> Настройки сохраняются автоматически.
              </div>
            </Panel>
          )}
          {tab === "data" && (
            <Suspense fallback={<p role="status">Загружаем данные…</p>}><DataSettings onImport={onImport} /></Suspense>
          )}
          {tab === "backups" && <Suspense fallback={<p role="status">Загружаем копии…</p>}><BackupSettings key={revision} /></Suspense>}
          {tab === "notifications" && <Suspense fallback={<p role="status">Загружаем настройки…</p>}><SystemSettings key={revision} /></Suspense>}
          {tab === "activity" && <Suspense fallback={<p role="status">Загружаем настройки…</p>}>
            <ActivitySettings key={revision} onReminders={() => setTab("notifications")} />
          </Suspense>}
          {tab === "about" && <Suspense fallback={<p role="status">Загружаем сведения…</p>}><About version={data.app_version} sqlite={data.sqlite_version} /></Suspense>}
          {canReset&&<div className="settings-section-reset">
            <Button variant="ghost" disabled={themeBusy} onClick={()=>{setResetError("");setConfirmReset(true);}}>Сбросить настройки раздела</Button>
            {resetMessage&&<p role="status">{resetMessage}</p>}
          </div>}
        </div>
      </div>
      {confirmReset&&<Modal title="Сбросить настройки раздела?"
        description="Параметры раздела вернутся к значениям по умолчанию. Записи, история и готовые копии сохранятся."
        onClose={()=>{if(!resetBusy)setConfirmReset(false);}}>
        <div className="planner-actions">
          <Button disabled={resetBusy} onClick={()=>setConfirmReset(false)}>Отмена</Button>
          <Button variant="primary" disabled={resetBusy} onClick={()=>void resetCurrent()}>Сбросить настройки</Button>
        </div>
        {resetError&&<p role="alert" className="form-error">{resetError}</p>}
      </Modal>}
    </>
  );
}
function ImportModal({
  onClose,
  onImport,
  busy,
}: {
  onClose: () => void;
  onImport: (input: string) => Promise<void>;
  busy: boolean;
}) {
  type Preview = {
    name: string;
    version: number;
    schedules: number;
    tasks: number;
    categories: number;
    goals: number;
    books: number;
    learning: number;
    marathons: number;
  };
  const [input, setInput] = useState(""),
    [name, setName] = useState(""),
    [error, setError] = useState(""),
    [preview, setPreview] = useState<Preview>(),
    [checking, setChecking] = useState(false);
  const fileRef = useRef<HTMLInputElement>(null);
  async function choose(e: ChangeEvent<HTMLInputElement>) {
    const file = e.target.files?.[0];
    if (!file) return;
    setInput("");
    setError("");
    setPreview(undefined);
    setName("");
    if (file.size > 4 * 1024 * 1024) {
      setError("Файл превышает лимит 4 MiB.");
      return;
    }
    try {
      const text = await file.text();
      setInput(text);
      setName(file.name);
    } catch {
      setError("Не удалось прочитать JSON. Проверьте формат файла.");
    }
  }
  return (
    <Modal
      title="Импортировать расписание"
      description="Только определения — без выдуманной истории выполнения"
      onClose={onClose}
    >
      <input
        className="visually-hidden"
        ref={fileRef}
        type="file"
        accept=".json,application/json"
        aria-label="Выбрать JSON-шаблон"
        onChange={(e) => void choose(e)}
      />
      <button
        className="import-dropzone"
        onClick={() => fileRef.current?.click()}
      >
        <Upload size={28} />
        <strong>{name || "Выберите JSON-файл"}</strong>
        <span>Формат LIFE CONTROL v1–v3 · до 4 МиБ</span>
      </button>
      <details className="json-paste">
        <summary>Или вставьте JSON-текст</summary>
        <label>
          JSON-шаблон
          <textarea
            rows={5}
            value={input}
            placeholder="Вставьте содержимое шаблона…"
            spellCheck={false}
            onChange={(e) => {
              setInput(e.target.value);
              setName("JSON из текста");
              setError("");
              setPreview(undefined);
            }}
            disabled={checking || busy}
          />
        </label>
      </details>
      <div className="import-safety">
        <ShieldCheck size={19} />
        <p>
          Импорт добавит шаблон отдельно. Существующие записи не заменяются.
          Структура, версия и параметры проверяются перед сохранением.
        </p>
      </div>
      {preview && (
        <section className="import-safety" aria-label="Предпросмотр шаблона">
          <div>
            <strong>{preview.name}</strong>
            <p>
              Версия {preview.version} · шаблонов {preview.schedules} · задач{" "}
              {preview.tasks} · категорий {preview.categories} · целей{" "}
              {preview.goals}
            </p>
            <p>
              Книг {preview.books} · направлений обучения {preview.learning} ·
              марафонов {preview.marathons}
            </p>
          </div>
        </section>
      )}
      {error && (
        <p className="error-inline" role="alert">
          {error}
        </p>
      )}
      <div className="modal-footer">
        <Button onClick={onClose} disabled={busy}>
          Отмена
        </Button>
        <Button
          variant="primary"
          icon={Upload}
          disabled={!input || busy || checking}
          onClick={() => {
            setError("");
            if (preview) {
              void onImport(input).catch((e) => setError(String(e)));
              return;
            }
            if (new Blob([input]).size > 4 * 1024 * 1024) {
              setError("Файл превышает лимит 4 МиБ.");
              return;
            }
            setChecking(true);
            void invoke<Preview>("planner_preview", { input })
              .then(setPreview)
              .catch((e) => setError(String(e)))
              .finally(() => setChecking(false));
          }}
        >
          {busy
            ? "Импортируем…"
            : checking
              ? "Проверяем…"
              : preview
                ? "Подтвердить импорт"
                : "Проверить шаблон"}
        </Button>
      </div>
    </Modal>
  );
}
