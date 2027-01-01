import { ManageCookiesButton } from "@/components/privacy-choices";
import { For, Show, type JSX } from "solid-js";
import { Button, InlineLoading, Theme } from "@/components/ui/carbon";
import { Icon } from "@/components/ui/icon";
import { dashTheme } from "@/components/dashboard/theme";
import { currentDashboardCopy } from "@/lxc-dashboard-i18n";
import { currentMiscCopy } from "@/lxc-misc-i18n";
import ArrowLeft16 from "@carbon/icons/es/arrow--left/16";
import Headset16 from "@carbon/icons/es/headset/16";
import Login16 from "@carbon/icons/es/login/16";
import UserFollow16 from "@carbon/icons/es/user--follow/16";

// Sign-in, registration and recovery all happen on the central KmerHosting account; these pages
// explain that and hand the visitor over to it (same split screen as the Dashboard sign-in).
const SLIDES = [
  { name: "LXC", main: "/auth/lxc-overview-960.webp", detail: "/auth/lxc-terminal-960.webp" },
  { name: "DirectAdmin", main: "/auth/panel-dark-960.webp", detail: "/auth/softaculous-960.webp" },
  { name: "Webmail", main: "/auth/webmail-960.webp", detail: "/auth/panel-apps-960.webp" },
] as const;

export function AuthHandoff(props: { title: string; lead: JSX.Element; action?: { href: string; label: string }; secondary?: { href: string; label: string }; loading?: string; children?: JSX.Element }) {
  const { theme, isDark } = dashTheme();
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
          <a data-kh-track="auth_handoff.vps_hosting_lxc" class="kh-auth__mobile-logo" href="/" aria-label="VPS Hosting (LXC)">
            <img src={isDark() ? "/brand/logo-white-transparent.png" : "/brand/logo-blue-transparent.png"} alt="" />
          </a>
          <div class="kh-auth__heading">
            <h1>{props.title}</h1>
            <div class="kh-auth__lead">{props.lead}</div>
          </div>
          <Show when={props.loading}>
            <InlineLoading description={props.loading} />
          </Show>
          <Show when={props.action}>
            {(action) => (
              <div class="kh-auth__actions">
                <Button data-kh-track="auth_handoff.continue" href={action().href} icon={Login16}>
                  {action().label}
                </Button>
                <Show when={props.secondary}>
                  {(secondary) => (
                    <Button data-kh-track="auth_handoff.other" kind="tertiary" href={secondary().href} icon={UserFollow16}>
                      {secondary().label}
                    </Button>
                  )}
                </Show>
              </div>
            )}
          </Show>
          {props.children}
          <nav class="kh-auth__foot">
            <a data-kh-track="auth_handoff.back_lxc" href="/">
              <Icon icon={ArrowLeft16} />
              {currentMiscCopy().backToLxc}
            </a>
            <a data-kh-track="auth_handoff.support" href="mailto:support@kmerhosting.com">
              <Icon icon={Headset16} />
              {currentDashboardCopy().support}
            </a>
            <ManageCookiesButton />
          </nav>
        </div>
      </main>
    </Theme>
  );
}
