import { For, Show, createEffect, createMemo, createSignal, on } from "solid-js";
import { Dialog } from "@kobalte/core/dialog";
import { Tag } from "@/components/ui/carbon";
import { Icon } from "@/components/ui/icon";
import { currentDashboardUiCopy } from "@/lxc-dashboard-ui-i18n";
import ChevronRight16 from "@carbon/icons/es/chevron--right/16";
import Search16 from "@carbon/icons/es/search/16";

// Ctrl+K / ⌘K search of the dashboard: actions, servers and pages, scored by label first.
export type PaletteItem = {
  id: string;
  group: "pages" | "instances" | "actions";
  label: string;
  hint?: string;
  keywords?: string;
  run: () => void;
};

const GROUP_ORDER: PaletteItem["group"][] = ["actions", "instances", "pages"];
const MAX_PER_GROUP = 6;

function normalize(text: string) {
  return text.toLowerCase().normalize("NFD").replace(/[̀-ͯ]/g, "");
}

function score(item: PaletteItem, terms: string[]) {
  const label = normalize(item.label);
  const rest = normalize(`${item.hint || ""} ${item.keywords || ""}`);
  let total = 0;
  for (const term of terms) {
    if (label.startsWith(term)) total += 4;
    else if (label.includes(term)) total += 3;
    else if (rest.includes(term)) total += 1;
    else return 0;
  }
  return total;
}

/** Ctrl+K / ⌘K opens the dashboard search from any page. */
export function paletteShortcut(onOpen: () => void) {
  const onKey = (event: KeyboardEvent) => {
    if ((event.ctrlKey || event.metaKey) && !event.altKey && event.key.toLowerCase() === "k") {
      event.preventDefault();
      onOpen();
    }
  };
  window.addEventListener("keydown", onKey);
  return () => window.removeEventListener("keydown", onKey);
}

export function CommandPalette(props: { open: boolean; items: PaletteItem[]; onClose: () => void; onOpened?: () => void }) {
  const ui = () => currentDashboardUiCopy();
  const [query, setQuery] = createSignal("");
  const [active, setActive] = createSignal(0);
  let list: HTMLUListElement | undefined;

  createEffect(on(() => props.open, (open) => open && props.onOpened?.()));

  const results = createMemo(() => {
    const terms = normalize(query()).split(/\s+/).filter(Boolean);
    const scored = props.items.map((item) => ({ item, score: terms.length ? score(item, terms) : 1 })).filter((entry) => entry.score > 0);
    return GROUP_ORDER.map((group) => ({
      group,
      items: scored
        .filter((entry) => entry.item.group === group)
        .sort((left, right) => right.score - left.score)
        .slice(0, terms.length ? MAX_PER_GROUP : group === "pages" ? 0 : MAX_PER_GROUP)
        .map((entry) => entry.item),
    })).filter((group) => group.items.length);
  });
  const flat = createMemo(() => results().flatMap((group) => group.items));
  const positions = createMemo(() => new Map(flat().map((item, position) => [item.id, position])));
  const current = () => Math.min(active(), Math.max(0, flat().length - 1));

  createEffect(() => {
    list?.querySelector<HTMLElement>(`[data-index="${current()}"]`)?.scrollIntoView({ block: "nearest" });
  });

  const close = () => {
    setQuery("");
    setActive(0);
    props.onClose();
  };
  const choose = (item: PaletteItem | undefined) => {
    if (!item) return;
    close();
    item.run();
  };
  const groupLabel = (group: PaletteItem["group"]) =>
    ({ pages: ui().searchGroupPages, instances: ui().searchGroupInstances, actions: ui().searchGroupActions })[group];

  return (
    <Dialog open={props.open} onOpenChange={(open) => !open && close()} modal>
      <Dialog.Portal>
        <div class="cds--modal is-visible command-palette">
          <Dialog.Content class="cds--modal-container cds--modal-container--sm" aria-label={ui().searchDashboard}>
            <div class="cds--modal-content command-palette__body">
              <div class="cds--search cds--search--lg" role="search">
                <div class="cds--search-magnifier" aria-hidden="true">
                  <Icon icon={Search16} class="cds--search-magnifier-icon" />
                </div>
                <label for="command-palette-search" class="cds--label cds--visually-hidden">
                  {ui().searchDashboard}
                </label>
                <input
                  id="command-palette-search"
                  class="cds--search-input"
                  type="text"
                  autocomplete="off"
                  autofocus
                  placeholder={ui().searchDashboardPlaceholder}
                  value={query()}
                  role="combobox"
                  aria-expanded={flat().length > 0}
                  aria-controls="command-palette-results"
                  aria-activedescendant={flat().length ? `command-palette-item-${current()}` : undefined}
                  onInput={(event) => {
                    setQuery(event.currentTarget.value);
                    setActive(0);
                  }}
                  onKeyDown={(event) => {
                    if (event.key === "ArrowDown") {
                      event.preventDefault();
                      setActive((value) => Math.min(flat().length - 1, value + 1));
                    } else if (event.key === "ArrowUp") {
                      event.preventDefault();
                      setActive((value) => Math.max(0, value - 1));
                    } else if (event.key === "Enter") {
                      event.preventDefault();
                      choose(flat()[current()]);
                    }
                  }}
                />
              </div>
              <Show when={flat().length} fallback={<p class="command-palette__empty">{query() ? ui().searchNoResults : ui().searchStartTyping}</p>}>
                <ul id="command-palette-results" ref={list} class="command-palette__results" role="listbox" aria-label={ui().searchDashboard}>
                  <For each={results()}>
                    {(group) => (
                      <li role="presentation">
                        <p class="command-palette__group">{groupLabel(group.group)}</p>
                        <ul role="presentation">
                          <For each={group.items}>
                            {(item) => {
                              const position = () => positions().get(item.id) ?? 0;
                              return (
                                <li data-kh-track="command_palette.choose"
                                  id={`command-palette-item-${position()}`}
                                  data-index={position()}
                                  role="option"
                                  aria-selected={position() === current()}
                                  class={position() === current() ? "command-palette__item is-active" : "command-palette__item"}
                                  onMouseMove={() => setActive(position())}
                                  onClick={() => choose(item)}
                                >
                                  <span class="command-palette__label">{item.label}</span>
                                  <Show when={item.hint}>
                                    <span class="command-palette__hint">{item.hint}</span>
                                  </Show>
                                  <Show when={position() === current()}>
                                    <Icon icon={ChevronRight16} />
                                  </Show>
                                </li>
                              );
                            }}
                          </For>
                        </ul>
                      </li>
                    )}
                  </For>
                </ul>
              </Show>
              <p class="command-palette__keys" aria-hidden="true">
                <Tag size="sm" type="gray">↑</Tag>
                <Tag size="sm" type="gray">↓</Tag> {ui().searchKeysMove}
                <Tag size="sm" type="gray">Enter</Tag> {ui().searchKeysOpen}
                <Tag size="sm" type="gray">Esc</Tag> {ui().searchKeysClose}
              </p>
            </div>
          </Dialog.Content>
        </div>
      </Dialog.Portal>
    </Dialog>
  );
}
