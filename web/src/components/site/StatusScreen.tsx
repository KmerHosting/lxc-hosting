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
      <div class="kh-status__body">
        <Show when={props.logo}>
          <div class="kh-status__logo">{props.logo}</div>
        </Show>
        <h1 id="kh-status-title" class="kh-status__title">
          {props.title}
        </h1>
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
                <Button kind={action.kind ?? "primary"} href={action.href} onClick={action.onClick} icon={action.icon}>
                  {action.label}
                </Button>
              )}
            </For>
          </div>
        </Show>
      </div>
    </section>
  );
}
