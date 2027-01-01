import { render } from "solid-js/web";
import { createEffect, ErrorBoundary, lazy, on, onCleanup, onMount, type JSX } from "solid-js";
import { Router, useLocation, type RouteDefinition } from "@solidjs/router";
import { i18n, initI18n, savedLocale } from "./i18n";
import { isRtl } from "./lib/locales";
import { locale } from "./locale";
import { PromoBanner } from "./components/site/PromoBanner";
import { SwitcherThumbs } from "./components/site/SwitcherThumbs";
import { LxcStatusScreen, PlatformGate } from "./components/site/PlatformGate";
import { errorStatus } from "./lib/http-status";
import { installStaleReload } from "./lib/stale-reload";
import { installUsageStatistics } from "./lib/usage";
import { trackPage } from "./lib/usage-events";
import { PrivacyCenter } from "./components/privacy-choices";

installStaleReload();
installUsageStatistics();

// The page routes of the TanStack app (src/routes there), same paths. The dashboard pages render
// inside DashboardShell, the layout of /dashboard.
const routes: RouteDefinition[] = [
  { path: "/", component: lazy(() => import("./pages/index")) },
  { path: "/about", component: lazy(() => import("./pages/about")) },
  { path: "/contact", component: lazy(() => import("./pages/contact")) },
  { path: "/pricing", component: lazy(() => import("./pages/pricing")) },
  { path: "/lxc", component: lazy(() => import("./pages/lxc")) },
  { path: "/lxc-vs-kvm", component: lazy(() => import("./pages/lxc-vs-kvm")) },
  { path: "/distributions", component: lazy(() => import("./pages/distributions")) },
  { path: "/deploy", component: lazy(() => import("./pages/deploy")) },
  { path: "/checkout", component: lazy(() => import("./pages/checkout")) },
  { path: "/login", component: lazy(() => import("./pages/login")) },
  { path: "/register", component: lazy(() => import("./pages/register")) },
  { path: "/forgot-password", component: lazy(() => import("./pages/forgot-password")) },
  { path: "/reset-password", component: lazy(() => import("./pages/reset-password")) },
  { path: "/legal/terms", component: lazy(() => import("./pages/legal.terms")) },
  { path: "/legal/privacy", component: lazy(() => import("./pages/legal.privacy")) },
  { path: "/legal/abuse", component: lazy(() => import("./pages/legal.abuse")) },
  {
    path: "/dashboard",
    component: lazy(() => import("./components/dashboard/DashboardShell")),
    children: [
      { path: "/", component: lazy(() => import("./pages/dashboard/index")) },
      { path: "/instances", component: lazy(() => import("./pages/dashboard/instances")) },
      { path: "/instances/:id", component: lazy(() => import("./pages/dashboard/instance")) },
      { path: "/databases", component: lazy(() => import("./pages/dashboard/databases")) },
      { path: "/databases/new", component: lazy(() => import("./pages/dashboard/database-new")) },
      { path: "/databases/:id", component: lazy(() => import("./pages/dashboard/database")) },
      { path: "/billing", component: lazy(() => import("./pages/dashboard/billing")) },
      { path: "/history", component: lazy(() => import("./pages/dashboard/history")) },
      { path: "/profile", component: lazy(() => import("./pages/dashboard/profile")) },
      { path: "/free-vps", component: lazy(() => import("./pages/dashboard/free-vps")) },
      { path: "/custom/:id", component: lazy(() => import("./pages/dashboard/custom")) },
      { path: "/instances/:id/terminal", component: lazy(() => import("./pages/dashboard/terminal")) },
    ],
  },
  { path: "*404", component: () => <LxcStatusScreen kind="notFound" /> },
];

function Root(props: { children?: JSX.Element }) {
  const location = useLocation();
  createEffect(on(() => location.pathname, () => trackPage()));
  onMount(() => {
    void initI18n();
    const sync = (event: Event) => {
      const next = event instanceof CustomEvent ? String(event.detail) : document.documentElement.lang;
      document.documentElement.dir = isRtl(next) ? "rtl" : "ltr";
      void i18n.changeLanguage(next);
    };
    window.addEventListener("kmerhosting:language-change", sync);
    // Announce the saved language once the page is ready so every page opens in it.
    const initial = savedLocale();
    if (initial !== "en") {
      document.documentElement.lang = initial;
      window.dispatchEvent(new CustomEvent("kmerhosting:language-change", { detail: initial }));
    }
    onCleanup(() => window.removeEventListener("kmerhosting:language-change", sync));
  });
  return (
    <>
      <PromoBanner locale={locale()} surface="lxc" />
      <SwitcherThumbs />
      <PrivacyCenter />
      <PlatformGate>
        <ErrorBoundary
          fallback={(error, reset) => {
            console.error(error);
            return <LxcStatusScreen status={errorStatus(error) ?? 500} onRetry={reset} />;
          }}
        >
          {props.children}
        </ErrorBoundary>
      </PlatformGate>
    </>
  );
}

render(() => <Router root={Root}>{routes}</Router>, document.getElementById("app")!);
