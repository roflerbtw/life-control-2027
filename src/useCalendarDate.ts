import { useEffect, useState } from "react";
import { localDay, timezone } from "./planner/model";

// Dates do not need to re-render the application at every minute boundary.
// Calendar arithmetic keeps the next midnight correct across local DST changes.
export function useCalendarDate(active: boolean) {
  const [date, setDate] = useState(() => ({
    day: localDay(new Date()),
    zone: timezone(),
  }));
  useEffect(() => {
    if (!active) return;
    let timer: number;
    const refresh = () => {
      window.clearTimeout(timer);
      const current = new Date();
      const day = localDay(current);
      const zone = timezone();
      setDate((previous) =>
        previous.day === day && previous.zone === zone
          ? previous
          : { day, zone },
      );
      const midnight = new Date(current);
      midnight.setHours(24, 0, 0, 20);
      // Check wall-clock changes too, without committing unchanged React state.
      timer = window.setTimeout(
        refresh,
        Math.max(50, Math.min(60000, midnight.getTime() - current.getTime())),
      );
    };
    refresh();
    window.addEventListener("focus", refresh);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener("focus", refresh);
    };
  }, [active]);
  return date;
}
