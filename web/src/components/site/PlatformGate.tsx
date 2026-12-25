import { Show, createSignal, onCleanup, onMount, type JSX } from "solid-js";
import { Theme } from "@/components/ui/carbon";
import { dashTheme } from "@/components/dashboard/theme";
import { ConnectionStatus } from "./ConnectionStatus";
import { StatusScreen, type StatusAction } from "./StatusScreen";
import { StatusPageLink, StatusSupport, StatusTools } from "./StatusSupport";
import { fetchPlatformState, formatExpectedEnd, type PlatformState } from "@/lib/platform-status";
import { httpStatusPhrase } from "@/lib/http-status";
import { statusCopy } from "@/lib/status-copy";
import Home16 from "@carbon/icons/es/home/16";
import Login16 from "@carbon/icons/es/login/16";
import Renew16 from "@carbon/icons/es/renew/16";
import { createRetry } from "../../lib/error-retry";
import { retryCopy } from "../../lib/retry-copy";

// The status screens' language: the language event, else the saved kh_locale cookie, else <html lang>.
function statusLocale() {
  const [locale, setLocale] = createSignal("en");
  const read = (event?: Event) => {
    const saved = document.cookie
      .split(";")
      .map((part) => part.trim())
      .find((part) => part.startsWith("kh_locale="))
      ?.slice("kh_locale=".length);
    const detail = event instanceof CustomEvent && typeof event.detail === "string" ? event.detail : null;
    setLocale(detail || (saved ? decodeURIComponent(saved) : document.documentElement.lang) || "en");
  };
  onMount(() => {
    read();
    window.addEventListener("kmerhosting:language-change", read);
    onCleanup(() => window.removeEventListener("kmerhosting:language-change", read));
  });
  return locale;
}

function StatusFrame(props: { children: JSX.Element }) {
  const { theme } = dashTheme();
  return (
    <Theme theme={theme()} class="kh-carbon">
      {props.children}
    </Theme>
  );
}

function StatusLogo() {
  const { isDark } = dashTheme();
  return <img src={isDark() ? "/brand/logo-white-transparent.png" : "/brand/logo-blue-transparent.png"} alt="KmerHosting" width={40} height={40} />;
}

type StatusKind = "notFound" | "forbidden" | "error";
const KIND_STATUS: Record<StatusKind, number> = { notFound: 404, forbidden: 403, error: 500 };

export function LxcStatusScreen(props: { kind?: StatusKind; status?: number; onRetry?: () => void; fullPage?: boolean }) {
  const locale = statusLocale();
  const onRetry = createRetry(() => props.onRetry);
  const view = () => {
    const copy = statusCopy(locale());
    const code = props.status ?? KIND_STATUS[props.kind ?? "error"];
    const home: StatusAction = { label: copy.home, href: "/", icon: Home16 };
    const retry: StatusAction = { label: copy.retry, onClick: onRetry, icon: Renew16 };
    let text = copy.errorBody;
    let support = false;
    let actions: StatusAction[] = [retry, { ...home, kind: "tertiary" }];
    if (code === 401) {
      text = copy.unauthorizedBody;
      actions = [{ label: copy.signIn, href: "/login", icon: Login16 }];
      support = true;
    } else if (code === 403) {
      text = copy.forbiddenBody;
      actions = [home];
      support = true;
    } else if (code === 404 || code === 410) {
      text = copy.notFoundBody;
      actions = [home];
      support = true;
    } else if (code === 429) {
      text = copy.tooManyBody;
    } else if (code >= 400 && code < 500) {
      text = copy.badRequestBody;
      actions = [home];
      support = true;
    }
    return { code, text, actions, support: support ? copy.support : null };
  };
  return (
    <StatusFrame>
      <StatusScreen
        fullPage={props.fullPage ?? true}
        logo={<StatusLogo />}
        code={String(view().code)}
        title={httpStatusPhrase(view().code)}
        text={view().text}
        actions={view().actions}
        support={<Show when={view().support}>{(label) => <StatusSupport label={label()} locale={locale()} />}</Show>}
      />
    </StatusFrame>
  );
}

/** Shows the maintenance screen while the administrator console has LXC in maintenance. */
export function PlatformGate(props: { children: JSX.Element }) {
  const locale = statusLocale();
  const copy = () => statusCopy(locale());
  const [state, setState] = createSignal<PlatformState | null>(null);

  onMount(() => {
    let active = true;
    const check = () => {
      void fetchPlatformState("lxc").then((next) => {
        if (active) setState(next);
      });
    };
    check();
    const timer = window.setInterval(check, 60_000);
    const onVisible = () => {
      if (document.visibilityState === "visible") check();
    };
    document.addEventListener("visibilitychange", onVisible);
    window.addEventListener("online", check);
    onCleanup(() => {
      active = false;
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", onVisible);
      window.removeEventListener("online", check);
    });
  });

  const end = () => (state()?.maintenance ? formatExpectedEnd(state()!.expectedEnd, locale()) : null);
  return (
    <>
      <Show when={state()?.maintenance} fallback={props.children}>
        <StatusFrame>
          <StatusScreen
            fullPage
            loading
            statusLink={<StatusPageLink locale={locale()} />}
            tools={<StatusTools locale={locale()} homeLabel={copy().home} />}
            logo={<StatusLogo />}
            code="503"
            title={httpStatusPhrase(503)}
            text={state()?.reason || copy().maintenanceBody}
            meta={end() ? copy().maintenanceBack.replace("{{time}}", end()!) : copy().maintenanceSoon}
            actions={[{ label: copy().reload, onClick: () => window.location.reload(), icon: Renew16 }]}
            support={<StatusSupport label={copy().support} locale={locale()} />}
          />
        </StatusFrame>
      </Show>
      <StatusFrame>
        <ConnectionStatus offlineLabel={copy().offlineTitle} onlineLabel={copy().backOnline} retryLabel={retryCopy(locale())} />
      </StatusFrame>
    </>
  );
}
