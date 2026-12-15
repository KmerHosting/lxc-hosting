import { createEffect, on } from "solid-js";

// Step forms swap their content in place, so the new step can start above the screen. When it does,
// jump to the top of the form before the new step is painted.
// The jump must be instant: <html> scrolls smoothly, and a button pressed while the page glides
// slides away from the pointer before it is released, so the click is lost.
export function scrollToStep(step: () => number, form: () => HTMLElement | undefined) {
  createEffect(
    on(
      step,
      () => {
        const element = form();
        if (!element) return;
        // Already in view under the fixed header: leave the page where it is.
        if (element.getBoundingClientRect().top >= parseFloat(getComputedStyle(element).scrollMarginTop)) return;
        element.scrollIntoView({ block: "start", behavior: "instant" });
      },
      { defer: true },
    ),
  );
}
