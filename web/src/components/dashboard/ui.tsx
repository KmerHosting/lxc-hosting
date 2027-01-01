import { say } from "@/portal-text";
import { For, Index, Show, createEffect, createSignal, onCleanup, type JSX } from "solid-js";
import { Portal } from "solid-js/web";
import { A } from "@solidjs/router";
import { Button, IconTooltip, Tag, buttonClass, type TagType } from "@/components/ui/carbon";
import { Icon } from "@/components/ui/icon";
import { statusClass } from "@/data/instances";
import { currentDashboardUiCopy } from "@/lxc-dashboard-ui-i18n";
import Download16 from "@carbon/icons/es/download/16";
import ErrorFilled20 from "@carbon/icons/es/error--filled/20";
import CheckmarkFilled20 from "@carbon/icons/es/checkmark--filled/20";
import Close16 from "@carbon/icons/es/close/16";

// Building blocks shared by the dashboard pages (status dots, page header, panels, KPIs, tables,
// toasts, skeletons), with the same classes as the source's dashboard/ui.tsx.
export type StatusTone = "positive" | "caution" | "information" | "info" | "negative" | "neutral";

/** A state shown as a coloured dot with its name beside it. */
export function StatusDot(props: { tone: StatusTone; children: JSX.Element }) {
  return (
    <span class={`kd-status kd-status--${props.tone}`}>
      <span class="kd-status__dot" aria-hidden="true" />
      <span class="kd-status__label">{props.children}</span>
    </span>
  );
}

export function StatusTag(props: { status: string; label?: string }) {
  const kind = () => statusClass(props.status).split("--")[1] as StatusTone | undefined;
  return <StatusDot tone={kind() ?? "neutral"}>{props.label ?? String(props.status).replaceAll("_", " ")}</StatusDot>;
}

/** Invoices and receipts keep their filled tag. */
const documentTagType: Record<string, TagType> = { positive: "green", caution: "warm-gray", information: "blue", negative: "red" };

export function DocumentStatusTag(props: { status: string }) {
  const kind = () => statusClass(props.status).split("--")[1];
  return (
    <Tag type={(kind() && documentTagType[kind()!]) || "cool-gray"} size="sm" class="kd-tag">
      {String(props.status).replaceAll("_", " ")}
    </Tag>
  );
}

/** "Home > Instances > server > Web terminal" above detail pages. */
export function PageBreadcrumb(props: { trail: Array<{ label: string; to?: string }> }) {
  const ui = () => currentDashboardUiCopy();
  const crumbs = () => [{ label: ui().crumbHome, to: "/dashboard" as string | undefined }, ...props.trail];
  return (
    <nav class="cds--breadcrumb cds--breadcrumb--no-trailing-slash kd-breadcrumb" aria-label={say("Breadcrumb")}>
      <ol class="cds--breadcrumb cds--breadcrumb--no-trailing-slash">
        <For each={crumbs()}>
          {(crumb, index) => {
            const last = () => index() === crumbs().length - 1;
            return (
              <li class={`cds--breadcrumb-item${last() ? " cds--breadcrumb-item--current" : ""}`}>
                <Show when={!last() && crumb.to} fallback={<span>{crumb.label}</span>}>
                  <A data-kh-track="breadcrumb.open" href={crumb.to!} class="cds--link">
                    {crumb.label}
                  </A>
                </Show>
              </li>
            );
          }}
        </For>
      </ol>
    </nav>
  );
}

export function PageHeader(props: { title: JSX.Element; lead?: JSX.Element; actions?: JSX.Element; back?: JSX.Element }) {
  return (
    <Show
      when={props.back}
      fallback={
        <header class="kd-page-header kd-page-header--compact">
          <h1 class="cds--visually-hidden">{props.title}</h1>
          <Show when={props.actions}>
            <div class="kd-page-header__actions">{props.actions}</div>
          </Show>
        </header>
      }
    >
      <header class="kd-page-header">
        <div class="kd-page-header__back">{props.back}</div>
        <div class="kd-page-header__row">
          <div class="kd-page-header__text">
            <h1>{props.title}</h1>
            <Show when={props.lead}>
              <div class="kd-page-header__lead">{props.lead}</div>
            </Show>
          </div>
          <Show when={props.actions}>
            <div class="kd-page-header__actions">{props.actions}</div>
          </Show>
        </div>
      </header>
    </Show>
  );
}

export function Panel(props: { title?: JSX.Element; description?: JSX.Element; aside?: JSX.Element; children: JSX.Element; class?: string }) {
  return (
    <section class={`kd-panel ${props.class ?? ""}`}>
      <Show when={props.title || props.aside}>
        <div class="kd-panel__header">
          <div>
            <Show when={props.title}>
              <h2 class="kd-panel__title">{props.title}</h2>
            </Show>
            <Show when={props.description}>
              <p class="kd-panel__description">{props.description}</p>
            </Show>
          </div>
          <Show when={props.aside}>
            <div class="kd-panel__aside">{props.aside}</div>
          </Show>
        </div>
      </Show>
      {props.children}
    </section>
  );
}

/** One label over its value, inside a `<dl class="kd-facts">` grid. */
export function Fact(props: { label: JSX.Element; children: JSX.Element }) {
  return (
    <div>
      <dt>{props.label}</dt>
      <dd>{props.children}</dd>
    </div>
  );
}

export function Kpi(props: { icon: JSX.Element; label: string; value: JSX.Element; meta?: JSX.Element }) {
  return (
    <div class="kd-kpi">
      <div class="kd-kpi__top">
        <span class="kd-kpi__label">{props.label}</span>
        <span class="kd-kpi__icon" aria-hidden="true">
          {props.icon}
        </span>
      </div>
      <p class="kd-kpi__value">{props.value}</p>
      <Show when={props.meta}>
        <div class="kd-kpi__meta">{props.meta}</div>
      </Show>
    </div>
  );
}

export type TableColumn = { key: string; header: JSX.Element; align?: "end" };

export function SimpleTable(props: { columns: TableColumn[]; rows: { id: string; cells: Record<string, JSX.Element> }[]; empty: JSX.Element; label: string }) {
  const align = (column: TableColumn) => (column.align === "end" ? "kd-align-end" : undefined);
  return (
    <div class="cds--data-table-container kd-table">
      <div class="cds--data-table-content">
        <table class="cds--data-table cds--data-table--md" aria-label={props.label}>
          <thead>
            <tr>
              <For each={props.columns}>
                {(column) => (
                  <th scope="col" class={align(column)}>
                    <div class="cds--table-header-label">{column.header}</div>
                  </th>
                )}
              </For>
            </tr>
          </thead>
          <tbody aria-live="polite">
            <For each={props.rows}>
              {(row) => (
                <tr>
                  <For each={props.columns}>{(column) => <td class={align(column)}>{row.cells[column.key]}</td>}</For>
                </tr>
              )}
            </For>
            <Show when={props.rows.length === 0}>
              <tr>
                <td colSpan={props.columns.length} class="kd-empty">
                  {props.empty}
                </td>
              </tr>
            </Show>
          </tbody>
        </table>
      </div>
    </div>
  );
}

function Toast(props: { kind: "error" | "success"; title: string; timeout: number; onClose: () => void }) {
  createEffect(() => {
    props.title;
    const timer = window.setTimeout(() => props.onClose(), props.timeout);
    onCleanup(() => window.clearTimeout(timer));
  });
  return (
    <div class={`cds--toast-notification cds--toast-notification--${props.kind}`} role={props.kind === "error" ? "alert" : "status"}>
      <Icon icon={props.kind === "error" ? ErrorFilled20 : CheckmarkFilled20} size={20} class="cds--toast-notification__icon" title={`${props.kind} icon`} />
      <div class="cds--toast-notification__details">
        <div class="cds--toast-notification__title">{props.title}</div>
      </div>
      <button data-kh-track="toast.close_notification" type="button" class="cds--toast-notification__close-button" aria-label={say("Close notification")} onClick={() => props.onClose()}>
        <Icon icon={Close16} class="cds--toast-notification__close-icon" />
      </button>
    </div>
  );
}

/** Success and error toasts, rendered on <body> inside the page's Carbon theme classes. */
export function FeedbackToasts(props: { message?: string | null; error?: string | null; onClearMessage?: () => void; onClearError?: () => void }) {
  let anchor: HTMLSpanElement | undefined;
  const [themeClasses, setThemeClasses] = createSignal("");
  createEffect(() => {
    if (!(props.message || props.error)) return;
    const root = anchor?.closest<HTMLElement>(".cds--white, .cds--g10, .cds--g90, .cds--g100, .kd-root");
    setThemeClasses(
      root
        ? Array.from(root.classList)
            .filter((c) => /^cds--(white|g10|g90|g100)$/.test(c) || c === "kh-carbon" || c === "kd-root")
            .join(" ")
        : "",
    );
  });
  return (
    <>
      <span ref={anchor} hidden />
      <Show when={props.message || props.error}>
        <Portal mount={document.body}>
          <div class={themeClasses()} style={{ display: "contents" }}>
            <div class="kd-toasts">
              <Show when={props.error}>{(error) => <Toast kind="error" title={error()} timeout={8000} onClose={() => props.onClearError?.()} />}</Show>
              <Show when={props.message}>{(message) => <Toast kind="success" title={message()} timeout={5000} onClose={() => props.onClearMessage?.()} />}</Show>
            </div>
          </div>
        </Portal>
      </Show>
    </>
  );
}

export const money = (value: unknown) => `$${Number(value || 0).toFixed(2)}`;
export const signedMoney = (value: unknown) => `${Number(value) >= 0 ? "+" : "-"}$${Math.abs(Number(value || 0)).toFixed(2)}`;

export function DownloadButton(props: { href: string; label: string }) {
  return (
    <IconTooltip label={props.label} align="left">
      {(id) => (
        <a data-kh-track="download_button.a" href={props.href} download="" class={buttonClass("ghost", "sm", undefined, true)} aria-labelledby={id}>
          <Icon icon={Download16} class="cds--btn__icon" />
        </a>
      )}
    </IconTooltip>
  );
}

function SkeletonText(props: { width?: string; heading?: boolean }) {
  return <p class={`cds--skeleton__text${props.heading ? " cds--skeleton__heading" : ""}`} style={{ width: props.width ?? "100%" }} />;
}

export function KpiRowSkeleton(props: { count?: number }) {
  return (
    <div class="kd-kpis" aria-busy="true">
      <Index each={Array.from({ length: props.count ?? 4 })}>
        {() => (
          <div class="kd-kpi">
            <SkeletonText width="45%" />
            <SkeletonText heading width="55%" />
            <SkeletonText width="35%" />
          </div>
        )}
      </Index>
    </div>
  );
}

export function TableSkeleton(props: { columns: number; rows?: number }) {
  return (
    <div class="cds--skeleton cds--data-table-container kd-table-skeleton">
      <table class="cds--skeleton cds--data-table cds--data-table--lg">
        <tbody>
          <Index each={Array.from({ length: props.rows ?? 4 })}>
            {() => (
              <tr>
                <Index each={Array.from({ length: props.columns })}>
                  {() => (
                    <td>
                      <span />
                    </td>
                  )}
                </Index>
              </tr>
            )}
          </Index>
        </tbody>
      </table>
    </div>
  );
}

export function PanelSkeleton(props: { lines?: number; table?: { columns: number; rows?: number } }) {
  return (
    <section class="kd-panel" aria-busy="true">
      <SkeletonText heading width="30%" />
      <Index each={Array.from({ length: props.lines ?? 0 })}>{(_, index) => <SkeletonText width={`${[90, 75, 82, 60, 70, 55][index % 6]}%`} />}</Index>
      <Show when={props.table}>{(table) => <TableSkeleton columns={table().columns} rows={table().rows} />}</Show>
    </section>
  );
}

export { Button };
