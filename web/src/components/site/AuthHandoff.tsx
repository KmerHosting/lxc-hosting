import { For, Show, type JSX } from "solid-js";
import { Button, InlineLoading, Theme } from "@/components/ui/carbon";
import { Icon } from "@/components/ui/icon";
import { dashTheme } from "@/components/dashboard/theme";
import ChevronLeft16 from "@carbon/icons/es/chevron--left/16";
import ChevronRight16 from "@carbon/icons/es/chevron--right/16";

// Sign-in, registration and recovery all happen on the central KmerHosting account; these pages
// explain that and hand the visitor over to it (same split screen as the Dashboard sign-in).
const SLIDES = [
  { name: "DirectAdmin", main: "/auth/panel-dark-960.webp", detail: "/auth/softaculous-960.webp" },
  { name: "Webmail", main: "/auth/webmail-960.webp", detail: "/auth/panel-apps-960.webp" },
  { name: "LXC", main: "/auth/lxc-overview-960.webp", detail: "/auth/lxc-terminal-960.webp" },
] as const;

export function AuthHandoff(props: { title: string; lead: JSX.Element; action?: { href: string; label: string }; loading?: string; children?: JSX.Element }) {
  const { theme } = dashTheme();
  return (
    <Theme theme={theme()} class="kh-carbon kh-auth">
      <aside class="kh-auth__brand" aria-hidden="true">
        <img class="kh-auth__logo" src="/brand/logo-white-transparent.png" alt="" />
        {/* Real screens drifting slowly on a tilted plane, one after another (same as the Dashboard sign-in). */}
        <div class="auth-showcase">
          <For each={SLIDES}>
            {(slide, index) => (
              <figure class={`auth-showcase__slide auth-showcase__slide--${index() + 1}`}>
                <div class="auth-showcase__plane">
                  <img class="auth-showcase__main" src={slide.main} alt="" width={960} height={460} draggable={false} />
                  <img class="auth-showcase__detail" src={slide.detail} alt="" width={960} height={460} draggable={false} loading="lazy" />
                </div>
                <figcaption class="auth-showcase__caption">{slide.name}</figcaption>
              </figure>
            )}
          </For>
        </div>
        <p class="kh-auth__copyright">© {new Date().getFullYear()} KmerHosting</p>
      </aside>
      <main id="main-content" class="kh-auth__main">
        <div class="kh-auth__card">
          <a class="kh-auth__mobile-logo" href="/" aria-label="VPS Hosting (LXC) home">
            <img src="/brand/logo-blue-transparent.png" alt="" />
          </a>
          <h1>{props.title}</h1>
          <div class="kh-auth__lead">{props.lead}</div>
          <Show when={props.loading}>
            <InlineLoading description={props.loading} />
          </Show>
          <Show when={props.action}>
            {(action) => (
              <Button href={action().href} size="lg" icon={ChevronRight16} class="kh-auth__action">
                {action().label}
              </Button>
            )}
          </Show>
          {props.children}
          <p class="kh-auth__foot">
            <a href="/">
              <Icon icon={ChevronLeft16} style={{ "vertical-align": "middle" }} />
              Back to LXC hosting
            </a>
            <a href="mailto:support@kmerhosting.com">Support</a>
          </p>
        </div>
      </main>
    </Theme>
  );
}
