let active: ViewTransition | undefined;

export function stopThemeTransition() {
  active?.skipTransition();
}

// Capture the two settled palettes once. Crossfade their snapshots instead of
// recalculating every inherited color token on every animation frame.
export async function transitionTheme(update: () => void, animate: boolean) {
  stopThemeTransition();
  if (
    !animate ||
    document.hidden ||
    document.documentElement.dataset.visible === "false" ||
    typeof document.startViewTransition !== "function"
  ) {
    update();
    return;
  }
  const root = document.documentElement;
  root.dataset.themeTransition = "snapshot";
  let transition: ViewTransition;
  try {
    transition = document.startViewTransition(update);
  } catch {
    delete root.dataset.themeTransition;
    update();
    return;
  }
  active = transition;
  // Skipping an animation rejects ready, but still runs the update callback.
  void transition.ready.catch(() => {});
  void transition.finished
    .finally(() => {
      if (active === transition) {
        active = undefined;
        delete root.dataset.themeTransition;
      }
    })
    .catch(() => {});
  await transition.updateCallbackDone;
}
