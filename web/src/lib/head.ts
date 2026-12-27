import { createEffect } from "solid-js";
// Applies a route's head (title, meta, canonical link), the job TanStack's head() did. Tags this
// module added for the previous page are removed first, so pages do not leak meta into each other.
type HeadSpec = { meta?: Array<Record<string, string>>; links?: Array<Record<string, string>> };

type LooseHead = { meta?: Array<Record<string, string | undefined>>; links?: Array<Record<string, string>> };

const OWNED = "data-route-head";

/** Pass a function when the text is translated: it runs again when the language changes. */
export function setHead(spec: HeadSpec | (() => LooseHead)) {
  if (typeof document === "undefined") return;
  if (typeof spec === "function") {
    createEffect(() => applyHead(spec() as HeadSpec));
    return;
  }
  applyHead(spec);
}

function applyHead(spec: HeadSpec) {
  document.head.querySelectorAll(`[${OWNED}]`).forEach((node) => node.remove());
  for (const entry of spec.meta ?? []) {
    if ("title" in entry) {
      document.title = entry.title;
      continue;
    }
    const key = entry.name ? "name" : entry.property ? "property" : null;
    if (key) document.head.querySelector(`meta[${key}="${entry[key]}"]:not([${OWNED}])`)?.remove();
    const node = document.createElement("meta");
    for (const [attr, value] of Object.entries(entry)) node.setAttribute(attr, value);
    node.setAttribute(OWNED, "");
    document.head.appendChild(node);
  }
  for (const entry of spec.links ?? []) {
    const node = document.createElement("link");
    for (const [attr, value] of Object.entries(entry)) node.setAttribute(attr, value);
    node.setAttribute(OWNED, "");
    document.head.appendChild(node);
  }
}
