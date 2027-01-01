import { say } from "@/portal-text";
import { For, Show, createMemo, createSignal } from "solid-js";
import { Dynamic } from "solid-js/web";
import Ban from "lucide-solid/icons/ban";
import Briefcase from "lucide-solid/icons/briefcase";
import ChartColumn from "lucide-solid/icons/chart-column";
import Check from "lucide-solid/icons/check";
import CircleCheck from "lucide-solid/icons/circle-check";
import CircleSlash from "lucide-solid/icons/circle-slash";
import Code from "lucide-solid/icons/code";
import Database from "lucide-solid/icons/database";
import FileText from "lucide-solid/icons/file-text";
import Film from "lucide-solid/icons/film";
import Globe from "lucide-solid/icons/globe";
import MessagesSquare from "lucide-solid/icons/messages-square";
import Search from "lucide-solid/icons/search";
import ShieldCheck from "lucide-solid/icons/shield-check";
// lucide 1.x renamed triangle-alert (the same drawing) to triangle-exclamation-point.
import TriangleAlert from "lucide-solid/icons/triangle-exclamation-point";
import Workflow from "lucide-solid/icons/workflow";
import {
  APP_CATALOG,
  APP_CATEGORY_ORDER,
  appFit,
  appSupportsDistribution,
  formatDisk,
  formatRam,
  smallestSafePlan,
  supportedFamiliesLabel,
  type AppCategory,
  type AppFit,
  type CatalogApp,
  type PlanResources,
} from "@/data/apps";
import { appLogoUrl } from "@/data/app-logos";
import { plans } from "@/data/plans";
import { interpolateApps, type LxcAppsCopy } from "@/lxc-apps-i18n";

const CATEGORY_ICON: Record<AppCategory, typeof Globe> = {
  websites: Globe,
  productivity: FileText,
  developer: Code,
  backend: Database,
  automation: Workflow,
  analytics: ChartColumn,
  communication: MessagesSquare,
  business: Briefcase,
  security: ShieldCheck,
  media: Film,
};

const CATEGORY_LABEL: Record<AppCategory, keyof LxcAppsCopy> = {
  websites: "catWebsites",
  productivity: "catProductivity",
  developer: "catDeveloper",
  backend: "catBackend",
  automation: "catAutomation",
  analytics: "catAnalytics",
  communication: "catCommunication",
  business: "catBusiness",
  security: "catSecurity",
  media: "catMedia",
};

/**
 * Official logo of a catalog app (public/apps, sources in src/data/app-logos.ts) on a light tile,
 * so dark marks stay visible in dark mode. Falls back to the category icon.
 */
export function AppLogo(props: { slug: string; name: string; size?: "md" | "lg" }) {
  const url = () => appLogoUrl(props.slug);
  const fallback = () => {
    const category = APP_CATALOG.find((app) => app.slug === props.slug)?.category;
    return category ? CATEGORY_ICON[category] : Globe;
  };
  return (
    <span class={`kh-app-logo kh-app-logo--${props.size ?? "md"}`} aria-hidden="true">
      <Show when={url()} fallback={<Dynamic component={fallback()} size={18} />}>
        <img src={url()!} alt="" loading="lazy" decoding="async" />
      </Show>
    </span>
  );
}

export type AppAvailability = {
  app: CatalogApp;
  fit: AppFit;
  supported: boolean;
  disabled: boolean;
};

export function appAvailability(app: CatalogApp, resources: PlanResources & { freeDiskGb?: number | null }, distribution: string): AppAvailability {
  const fit = appFit(app, resources);
  const supported = appSupportsDistribution(app, distribution);
  return { app, fit, supported, disabled: !supported || fit === "blocked" };
}

/** Whether the current choice is still installable after a plan or distribution change. */
export function isAppSelectable(slug: string | null, resources: PlanResources & { freeDiskGb?: number | null }, distribution: string) {
  const app = APP_CATALOG.find((item) => item.slug === slug);
  return Boolean(app && !appAvailability(app, resources, distribution).disabled);
}

export function FitLabel(props: { fit: AppFit; copy: LxcAppsCopy }) {
  const icon = () => (props.fit === "safe" ? CircleCheck : props.fit === "tight" ? TriangleAlert : Ban);
  const text = () => (props.fit === "safe" ? props.copy.fitSafe : props.fit === "tight" ? props.copy.fitTight : props.copy.fitBlocked);
  return (
    <span class={`kh-app-fit kh-app-fit--${props.fit}`}>
      <Dynamic component={icon()} size={14} aria-hidden="true" />
      {text()}
    </span>
  );
}

function planName(code: string | null) {
  return plans.find((plan) => plan.code === code)?.name || "";
}

export function AppCatalogPicker(props: {
  copy: LxcAppsCopy;
  value: string | null;
  onChange: (slug: string | null) => void;
  resources: PlanResources & { freeDiskGb?: number | null };
  distribution: string;
  showNone?: boolean;
  exclude?: string[];
}) {
  const [term, setTerm] = createSignal("");
  const [category, setCategory] = createSignal<AppCategory | "all">("all");
  const exclude = () => props.exclude ?? [];

  const items = createMemo(() => {
    const needle = term().trim().toLowerCase();
    return APP_CATALOG.filter((app) => !exclude().includes(app.slug))
      .filter((app) => category() === "all" || app.category === category())
      .filter((app) => !needle || `${app.name} ${app.provider} ${app.description} ${say(app.description)}`.toLowerCase().includes(needle))
      .map((app) => appAvailability(app, props.resources, props.distribution))
      .sort((a, b) => Number(a.disabled) - Number(b.disabled) || APP_CATEGORY_ORDER.indexOf(a.app.category) - APP_CATEGORY_ORDER.indexOf(b.app.category));
  });

  const categories = () => APP_CATEGORY_ORDER.filter((item) => APP_CATALOG.some((app) => app.category === item && !exclude().includes(app.slug)));

  return (
    <div class="kh-app-catalog">
      <div class="kh-app-catalog__tools">
        <label class="kh-app-search">
          <Search size={16} aria-hidden="true" />
          <span class="kh-visually-hidden">{props.copy.search}</span>
          <input type="search" value={term()} placeholder={props.copy.search} onInput={(event) => setTerm(event.currentTarget.value)} />
        </label>
        <div class="kh-app-chips" role="group" aria-label={props.copy.categoriesLabel}>
          <For each={["all", ...categories()] as const}>
            {(item) => (
              <button data-kh-track="app_catalog_picker.all_categories" type="button" class="kh-app-chip" aria-pressed={category() === item} onClick={() => setCategory(item)}>
                {item === "all" ? props.copy.allCategories : props.copy[CATEGORY_LABEL[item]]}
              </button>
            )}
          </For>
        </div>
      </div>

      <div class="kh-app-grid" role="radiogroup" aria-label={props.copy.sectionTitle}>
        <Show when={(props.showNone ?? true) && category() === "all" && !term().trim()}>
          <button data-kh-track="app_catalog_picker.category" type="button" role="radio" aria-checked={props.value === null} class="kh-app-card kh-app-card--none" onClick={() => props.onChange(null)}>
            <span class="kh-app-card__head">
              <span class="kh-app-card__icon" aria-hidden="true">
                <CircleSlash size={18} />
              </span>
              <span class="kh-app-card__title">
                <strong>{props.copy.none}</strong>
              </span>
              <Show when={props.value === null}>
                <Check class="kh-app-card__check" size={16} aria-label={props.copy.selected} />
              </Show>
            </span>
            <span class="kh-app-card__desc">{props.copy.noneHelp}</span>
          </button>
        </Show>
        <For each={items()}>
          {(entry) => {
            const selected = () => props.value === entry.app.slug;
            const suggestion = entry.fit === "blocked" ? planName(smallestSafePlan(entry.app)) : "";
            return (
              <button data-kh-track="app_catalog_picker.slug"
                type="button"
                role="radio"
                aria-checked={selected()}
                aria-disabled={entry.disabled}
                disabled={entry.disabled}
                class={`kh-app-card${entry.disabled ? " kh-app-card--disabled" : ""}`}
                title={interpolateApps(props.copy.supportedOn, { distros: supportedFamiliesLabel(entry.app) })}
                onClick={() => !entry.disabled && props.onChange(entry.app.slug)}
              >
                <span class="kh-app-card__head">
                  <AppLogo slug={entry.app.slug} name={entry.app.name} />
                  <span class="kh-app-card__title">
                    <strong>{entry.app.name}</strong>
                    <span class="kh-app-card__provider">{interpolateApps(props.copy.byProvider, { provider: entry.app.provider })}</span>
                  </span>
                  <Show when={selected()}>
                    <Check class="kh-app-card__check" size={16} aria-label={props.copy.selected} />
                  </Show>
                </span>
                <span class="kh-app-card__desc">{say(entry.app.description)}</span>
                <span class="kh-app-card__facts">
                  <span>{interpolateApps(props.copy.disk, { size: formatDisk(entry.app.diskGb) })}</span>
                  <span>{interpolateApps(props.copy.ram, { size: formatRam(entry.app.minRamMb) })}</span>
                  <span>{interpolateApps(props.copy.version, { version: entry.app.version })}</span>
                </span>
                <Show
                  when={entry.supported}
                  fallback={
                    <span class="kh-app-fit kh-app-fit--blocked">
                      <Ban size={14} aria-hidden="true" />
                      {interpolateApps(props.copy.unsupportedDistro, { distro: props.distribution })}
                    </span>
                  }
                >
                  <FitLabel fit={entry.fit} copy={props.copy} />
                </Show>
                <Show when={entry.supported && suggestion}>
                  <span class="kh-app-card__hint">{interpolateApps(props.copy.fitBlockedHelp, { plan: suggestion })}</span>
                </Show>
              </button>
            );
          }}
        </For>
        <Show when={!items().length}>
          <p class="kh-app-empty">{props.copy.noResults}</p>
        </Show>
      </div>
    </div>
  );
}

/** One-line description of the chosen app, for summaries and dialogs. */
export function AppChoiceDetails(props: { app: CatalogApp; copy: LxcAppsCopy; fit: AppFit }) {
  return (
    <div class="kh-app-choice">
      <div class="kh-app-choice__head">
        <AppLogo slug={props.app.slug} name={props.app.name} size="lg" />
        <span class="kh-app-choice__name">
          <strong>{props.app.name}</strong>
          <span class="kh-app-card__provider">{interpolateApps(props.copy.byProvider, { provider: props.app.provider })}</span>
        </span>
      </div>
      <div class="kh-app-card__facts">
        <span>{interpolateApps(props.copy.disk, { size: formatDisk(props.app.diskGb) })}</span>
        <span>{interpolateApps(props.copy.ram, { size: formatRam(props.app.minRamMb) })}</span>
        <span>{interpolateApps(props.copy.version, { version: props.app.version })}</span>
      </div>
      <FitLabel fit={props.fit} copy={props.copy} />
      <p class="kh-app-choice__note">{interpolateApps(props.copy.supportedOn, { distros: supportedFamiliesLabel(props.app) })}</p>
      <Show when={props.app.notes}>
        <p class="kh-app-choice__note">{props.app.notes!.map((note) => say(note)).join(" ")}</p>
      </Show>
      <p class="kh-app-choice__note">{props.copy.installNoteAddress}</p>
    </div>
  );
}
