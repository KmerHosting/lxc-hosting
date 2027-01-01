import { For, Show, type JSX } from "solid-js";
import { Button } from "@/components/ui/carbon";
import { Icon, type IconDescriptor } from "@/components/ui/icon";
import Time16 from "@carbon/icons/es/time/16";

export type StatusAction = {
  label: string;
  href?: string;
  onClick?: () => void;
  kind?: "primary" | "tertiary" | "ghost";
  icon?: IconDescriptor;
};

// Full-page or in-page status screen (404, 403, 500, 503, offline): big digits behind the message.
export function StatusScreen(props: {
  code?: string;
  title: string;
  text: string;
  meta?: string;
  actions?: StatusAction[];
  fullPage?: boolean;
  logo?: JSX.Element;
  /** Shows a moving bar instead of the title, which stays for screen readers (503). */
  loading?: boolean;
  /** Buttons in the top corner (503). */
  tools?: JSX.Element;
  /** Link to status.kmerhosting.com in the opposite corner (503). */
  statusLink?: JSX.Element;
  /** Last button of the row: opens the support pop-up. */
  support?: JSX.Element;
  children?: JSX.Element;
}) {
  return (
    <section class={`kh-status${props.fullPage ? " kh-status--page" : ""}`} aria-labelledby="kh-status-title">
      <div class="kh-status__glow" aria-hidden="true" />
      <Show when={props.code}>
        <p class="kh-status__code" aria-hidden="true">
          {props.code}
        </p>
      </Show>
      <Show when={props.tools}>
        <div class="kh-status__tools">{props.tools}</div>
      </Show>
      {props.statusLink}
      <div class="kh-status__body">
        <Show when={props.logo}>
          <div class="kh-status__logo">{props.logo}</div>
        </Show>
        <h1 id="kh-status-title" class={props.loading ? "cds--visually-hidden" : "kh-status__title"}>
          {props.title}
        </h1>
        <Show when={props.loading}>
          <div class="kh-status__bar" aria-hidden="true" />
        </Show>
        <p class="kh-status__text">{props.text}</p>
        <Show when={props.meta}>
          <p class="kh-status__meta">
            <Icon icon={Time16} />
            {props.meta}
          </p>
        </Show>
        {props.children}
        <Show when={props.actions?.length}>
          <div class="kh-status__actions">
            <For each={props.actions}>
              {(action) => (
                <Button data-kh-track="status.action" kind={action.kind ?? "primary"} href={action.href} onClick={action.onClick} icon={action.icon}>
                  {action.label}
                </Button>
              )}
            </For>
            {props.support}
          </div>
        </Show>
      </div>
    </section>
  );
}
