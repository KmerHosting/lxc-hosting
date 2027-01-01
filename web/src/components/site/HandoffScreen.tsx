import { For, Show, type JSX } from "solid-js";
import { Button, Theme } from "@/components/ui/carbon";
import { Icon } from "@/components/ui/icon";
import { dashTheme } from "@/components/dashboard/theme";
import ErrorFilled16 from "@carbon/icons/es/error--filled/16";

type HandoffAction = { label: string; href: string; kind?: "primary" | "tertiary" | "ghost" };

// Hand-off screen while the Dashboard ticket is exchanged: logo, spinner, one line; or the error.
export function HandoffScreen(props: { title: string; text: string; message?: string; failed?: boolean; actions?: HandoffAction[]; children?: JSX.Element }) {
  const { theme, isDark } = dashTheme();
  return (
    <Theme theme={theme()} class="kh-carbon">
      <main id="main-content" class="kh-status kh-status--page kh-handoff" aria-labelledby="kh-handoff-title" aria-live="polite" aria-busy={!props.failed}>
        <div class="kh-status__glow" aria-hidden="true" />
        <div class="kh-status__body">
          <a data-kh-track="handoff.kmerhosting" class="kh-status__logo kh-handoff__logo" href="https://kmerhosting.com" target="_blank" rel="noreferrer" aria-label="KmerHosting">
            {/* The stacked mark with the KmerHosting name under it; drawn white in the dark theme. */}
            <img class={isDark() ? "kh-handoff__logo-img kh-handoff__logo-img--dark" : "kh-handoff__logo-img"} src="/brand/logo-stacked-blue.png" alt="" width={120} height={98} />
          </a>
          {/* While waiting, only the logo and the spinner with its short line are shown; the title and
              text stay for screen readers. They appear when something went wrong. */}
          <h1 id="kh-handoff-title" class={props.failed ? "kh-status__title" : "cds--visually-hidden"}>
            {props.title}
          </h1>
          <p class={props.failed ? "kh-status__text" : "cds--visually-hidden"}>{props.text}</p>
          <Show
            when={props.failed}
            fallback={
              <p class="kh-handoff__state">
                <span class="kh-handoff__spinner" aria-hidden="true" />
                <span>{props.message}</span>
              </p>
            }
          >
            <p class="kh-handoff__state kh-handoff__state--error" role="alert">
              <Icon icon={ErrorFilled16} />
              <span>{props.message}</span>
            </p>
          </Show>
          {props.children}
          <Show when={props.actions?.length}>
            <div class="kh-status__actions">
              <For each={props.actions}>
                {(action) => (
                  <Button data-kh-track="handoff.continue" kind={action.kind ?? "primary"} href={action.href}>
                    {action.label}
                  </Button>
                )}
              </For>
            </div>
          </Show>
        </div>
      </main>
    </Theme>
  );
}
