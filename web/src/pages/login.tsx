import { say } from "@/portal-text";
import { dash } from "@/lib/app-urls";
import { signInUrl } from "@/components/BalanceDialog";
import { Show, createSignal, onCleanup, onMount } from "solid-js";
import { useSearchParams } from "@solidjs/router";
import { isRtl, localeCookie, normalizeLocale } from "@/lib/locales";
import { AuthHandoff } from "@/components/site/AuthHandoff";
import { HandoffScreen } from "@/components/site/HandoffScreen";
import { currentLxcCopy } from "@/i18n";
import { currentMiscCopy } from "@/lxc-misc-i18n";
import { setHead } from "@/lib/head";

type ExchangeResponse = {
  ok?: boolean;
  returnPath?: string;
  error?: string;
  preferredLanguage?: string;
};

/** Only same-site paths: "/x" yes, "//evil.example" and absolute URLs no (open-redirect guard).
 *  Hardened from the source: "/\\evil.example" is refused too, since browsers read a backslash
 *  as a slash there and would leave the site. */
export function safeInternalPath(value: string | undefined) {
  const path = String(value || "").trim();
  if (path === "/dash") return "/dashboard";
  return path.startsWith("/") && !path.startsWith("//") && !path.startsWith("/\\") ? path : "/dashboard";
}

/** The Dashboard page that issues a fresh LXC sign-in ticket. */
const LXC_SIGN_IN_URL = dash("/services/lxc/");

/** How long the sign-in exchange may take before the page offers to try again. */
const SIGN_IN_TIMEOUT_MS = 25_000;

export default function Login() {
  setHead(() => ({
    meta: [
      { title: `${currentLxcCopy().signIn} — VPS Hosting (LXC)` },
      { name: "robots", content: "noindex" },
    ],
  }));
  const [search] = useSearchParams();
  // Both values are optional in links: a plain /login is valid.
  const ticket = typeof search.kh_sso === "string" ? search.kh_sso : "";
  const returnTo = typeof search.return_to === "string" ? search.return_to : "/dashboard";
  // The page to come back to goes along: an order waiting there is not lost.
  const signInLink = typeof search.return_to === "string" ? signInUrl(safeInternalPath(returnTo)) : LXC_SIGN_IN_URL;
  const registerLink = typeof search.return_to === "string" ? signInUrl(safeInternalPath(returnTo), "register") : dash("/register");
  const [error, setError] = createSignal("");
  const t = () => currentMiscCopy();
  const hasTicket = Boolean(ticket.trim());

  // The page reads the ticket once: the exchange is not restarted by later URL or language changes.
  onMount(() => {
    const normalizedTicket = ticket.trim();
    if (!normalizedTicket) return;
    let cancelled = false;
    const requestedReturnPath = safeInternalPath(returnTo);
    void (async () => {
      try {
        const response = await fetch("/api/auth/kmerhosting", {
          method: "POST",
          credentials: "same-origin",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ ticket: normalizedTicket }),
          // Never leave the customer on "Opening your dashboard" when the server is slow.
          signal: AbortSignal.timeout(SIGN_IN_TIMEOUT_MS),
        }).catch((fetchError: unknown) => {
          if (fetchError instanceof DOMException && (fetchError.name === "TimeoutError" || fetchError.name === "AbortError")) {
            throw new Error(t().signInSlow);
          }
          throw new Error(t().signInNetwork);
        });
        const payload = (await response.json().catch(() => null)) as ExchangeResponse | null;
        if (!response.ok || !payload?.ok) {
          throw new Error(payload?.error || say("Action failed"));
        }
        if (!cancelled) {
          const locale = normalizeLocale(payload.preferredLanguage);
          if (locale) {
            document.cookie = localeCookie(locale, ".kmerhosting.com");
            document.documentElement.lang = locale;
            document.documentElement.dir = isRtl(locale) ? "rtl" : "ltr";
          }
          // A full navigation (not history.replaceState) once the session cookie is set.
          window.location.replace(safeInternalPath(payload.returnPath || requestedReturnPath));
        }
      } catch (exchangeError) {
        if (!cancelled) setError(exchangeError instanceof Error ? exchangeError.message : say("Action failed"));
      }
    })();
    onCleanup(() => {
      cancelled = true;
    });
  });

  return (
    <Show when={hasTicket} fallback={
        <AuthHandoff
          title={currentLxcCopy().signIn}
          lead={t().signInLead}
          action={{ href: signInLink, label: t().continueWithKmer }}
          secondary={{ href: registerLink, label: currentLxcCopy().createAccount }}
        />
      }>
      {/* Coming from the Dashboard with a ticket: the same hand-off screen as the Dashboard sign-in
          (logo, spinner, one line), or the error with a way to try again. */}
      <HandoffScreen
        title={error() ? t().signInFailedTitle : t().signingInTitle}
        text={error() ? t().signInFailedText : t().signingInLead}
        message={error() || t().openingDashboard}
        failed={Boolean(error())}
        actions={
          error()
            ? [
                { label: t().tryAgain, href: signInLink },
                { label: t().backToLxc, href: "/", kind: "tertiary" },
              ]
            : []
        }
      />
    </Show>
  );
}
