import { menuKey } from "@/lib/usage";
import { say } from "@/portal-text";
import { currentHomeCopy } from "@/lxc-home-i18n";
import { currentOrderCopy } from "@/lxc-order-i18n";
import { dash } from "@/lib/app-urls";
import { For, Show, Suspense, createMemo, createSignal, onCleanup, onMount, type JSX } from "solid-js";
import { A, useLocation, useNavigate } from "@solidjs/router";
import { Theme } from "@/components/ui/carbon";
import { Icon, type IconDescriptor } from "@/components/ui/icon";
import { currentBillingCopy } from "@/lxc-billing-i18n";
import { currentDashboardCopy } from "@/lxc-dashboard-i18n";
import { currentDashboardUiCopy } from "@/lxc-dashboard-ui-i18n";
import { currentDeployInstanceLabel } from "@/lxc-deploy-i18n";
import { currentLxcCopy } from "@/i18n";
import { readSessionUser } from "@/lib/session-user";
import { signOut } from "@/lib/sign-out";
import { setHead } from "@/lib/head";
import { dashTheme } from "./theme";
import { PanelSkeleton } from "./ui";
import { AdminViewBanner } from "./AdminViewBanner";
import { MemberBanner } from "./MemberBanner";
import { may, member } from "@/lib/member-access";
import { RenewalCreditBanner } from "./RenewalCreditBanner";
import { CommandPalette, paletteShortcut, type PaletteItem } from "./CommandPalette";
import Asleep20 from "@carbon/icons/es/asleep/20";
import Dashboard16 from "@carbon/icons/es/dashboard/16";
import Deploy16 from "@carbon/icons/es/deploy/16";
import Headset20 from "@carbon/icons/es/headset/20";
import Launch16 from "@carbon/icons/es/launch/16";
import Launch20 from "@carbon/icons/es/launch/20";
import Light20 from "@carbon/icons/es/light/20";
import Login16 from "@carbon/icons/es/login/16";
import Logout16 from "@carbon/icons/es/logout/16";
import OpenPanelLeft20 from "@carbon/icons/es/open-panel--left/20";
import RecentlyViewed16 from "@carbon/icons/es/recently-viewed/16";
import Screen16 from "@carbon/icons/es/screen/16";
import Search20 from "@carbon/icons/es/search/20";
import Settings16 from "@carbon/icons/es/settings/16";
import UserAvatar16 from "@carbon/icons/es/user--avatar/16";
import UserAvatar20 from "@carbon/icons/es/user--avatar/20";
import Wallet16 from "@carbon/icons/es/wallet/16";
import Cloud16 from "@carbon/icons/es/cloud/16";
import DataBase16 from "@carbon/icons/es/data--base/16";
import Layers16 from "@carbon/icons/es/layers/16";
import Rocket16 from "@carbon/icons/es/rocket/16";
import ChevronDown20 from "@carbon/icons/es/chevron--down/20";
import Close20 from "@carbon/icons/es/close/20";
import Menu20 from "@carbon/icons/es/menu/20";
import { portalFetch } from "@/lib/portal-fetch";

type CurrentUser = { email: string; fullName?: string | null };
type NavItem = { to: string; label: string; icon: IconDescriptor; exact?: boolean };
type NavGroup = { title: string; icon: IconDescriptor; items: NavItem[] };
type PaletteInstance = { id: string; hostname: string; planName?: string; status?: string; ipv4?: string | null };

export const DASH_MAIN_ID = "kd-main";

function initials(user: CurrentUser) {
  const name = user.fullName?.trim() || user.email.split("@")[0];
  return name
    .split(/\s+/)
    .map((part) => part[0])
    .join("")
    .slice(0, 2)
    .toUpperCase();
}

// Dashboard pages are drawn at 90 % (src/dash-density.scss). Set to null to roll back to 100 %.
const DASHBOARD_DENSITY: "compact" | null = "compact";

// Same behaviour as the main dashboard (dash.kmerhosting.com): on desktop the sidebar stays open
// unless the customer chose the automatic sidebar, a narrow icon rail. The choice is kept in this
// browser. On compact screens the sidebar is an overlay opened from the menu button.
const SIDENAV_MODE_KEY = "kmerhosting_lxc_sidenav_mode";

function readSideNavMode(): "auto" | "pinned" {
  try {
    return window.localStorage.getItem(SIDENAV_MODE_KEY) === "auto" ? "auto" : "pinned";
  } catch {
    return "pinned";
  }
}

/** /api/auth/me, updated in place by the profile page's "yts:user-updated" event. Null when signed
 *  out, undefined until the answer is in (or when the server gave none). */
function currentUser() {
  const [user, setUser] = createSignal<CurrentUser | null | undefined>(undefined);
  void readSessionUser<CurrentUser>().then(setUser);
  const update = (event: Event) => setUser((current) => ({ ...current, ...(event as CustomEvent<CurrentUser>).detail }) as CurrentUser);
  window.addEventListener("yts:user-updated", update);
  onCleanup(() => window.removeEventListener("yts:user-updated", update));
  return user;
}

function isActive(pathname: string, item: NavItem) {
  return item.exact ? pathname === item.to || pathname === `${item.to}/` : pathname.startsWith(item.to);
}

export function DashboardShell(props: { children?: JSX.Element }) {
  const location = useLocation();
  const navigate = useNavigate();
  const copy = () => currentDashboardCopy();
  const ui = () => currentDashboardUiCopy();
  const profileCopy = () => currentLxcCopy();
  const billingCopy = () => currentBillingCopy();
  const deployLabel = () => currentDeployInstanceLabel();
  const theme = dashTheme();
  const user = currentUser();

  setHead(() => ({
    meta: [
      { title: `${say("Dashboard")} — VPS Hosting (LXC)` },
      { name: "robots", content: "noindex" },
    ],
  }));

  const [mode, setMode] = createSignal<"auto" | "pinned">(readSideNavMode());
  const [compact, setCompact] = createSignal(false);
  const pinned = () => mode() === "pinned" && !compact();
  const chooseMode = (next: "auto" | "pinned") => {
    setMode(next);
    try {
      window.localStorage.setItem(SIDENAV_MODE_KEY, next);
    } catch {
      // The choice then lasts until the page is reloaded.
    }
  };

  const [accountOpen, setAccountOpen] = createSignal(false);
  const [sideNavExpanded, setSideNavExpanded] = createSignal(false);
  const toggleSideNav = () => setSideNavExpanded(!sideNavExpanded());
  // Rail shown as icons only (wide screen, sidebar closed).
  const railCollapsed = () => !compact() && !pinned() && !sideNavExpanded();

  const [paletteOpen, setPaletteOpen] = createSignal(false);
  const [paletteInstances, setPaletteInstances] = createSignal<PaletteInstance[]>([]);
  const [shortcutLabel, setShortcutLabel] = createSignal("Ctrl+K");
  const openPalette = () => {
    setAccountOpen(false);
    setPaletteOpen(true);
  };
  const loadPaletteInstances = () => {
    void portalFetch("/api/instances")
      .then((response) => (response.ok ? response.json() : { instances: [] }))
      .then((payload) => setPaletteInstances(payload.instances || []))
      .catch(() => undefined);
  };

  onMount(() => {
    const root = document.documentElement;
    if (DASHBOARD_DENSITY) root.dataset.density = DASHBOARD_DENSITY;
    const media = window.matchMedia("(max-width: 65.99rem)");
    const sync = () => {
      setCompact(media.matches);
      setMode(readSideNavMode());
    };
    sync();
    media.addEventListener("change", sync);
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") setSideNavExpanded(false);
    };
    window.addEventListener("keydown", onKey);
    if (/Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent)) setShortcutLabel("⌘K");
    const stopShortcut = paletteShortcut(openPalette);
    onCleanup(() => {
      if (DASHBOARD_DENSITY) delete root.dataset.density;
      media.removeEventListener("change", sync);
      window.removeEventListener("keydown", onKey);
      stopShortcut();
    });
  });

  const groups = createMemo<NavGroup[]>(() => [
    {
      title: copy().lxcHosting ?? "VPS Server",
      icon: Cloud16,
      items: [
        { to: "/dashboard", label: copy().overview, icon: Dashboard16, exact: true },
        { to: "/dashboard/instances", label: copy().instances, icon: Screen16 },
        ...(may("billing.spend") ? [{ to: "/deploy", label: deployLabel(), icon: Deploy16 }] : []),
        // Free services stay with the owner of the account.
        ...(member() ? [] : [{ to: "/dashboard/free-vps", label: "Free VPS", icon: Rocket16 }]),
      ],
    },
    {
      title: currentOrderCopy().databaseHosting,
      icon: DataBase16,
      items: [
        { to: "/dashboard/databases", label: currentOrderCopy().databases, icon: DataBase16, exact: true },
        ...(may("billing.spend") ? [{ to: "/dashboard/databases/new", label: currentOrderCopy().createDatabase, icon: Layers16, exact: true }] : []),
      ],
    },
    {
      title: ui().accountMenu,
      icon: UserAvatar16,
      items: [
        ...(may("billing.view") ? [{ to: "/dashboard/billing", label: billingCopy().title, icon: Wallet16 }] : []),
        ...(member() ? [] : [{ to: "/dashboard/profile", label: currentHomeCopy().profileSettings, icon: Settings16 }]),
        ...(may("billing.view") ? [{ to: "/dashboard/history", label: profileCopy().historyTitle, icon: RecentlyViewed16 }] : []),
      ],
    },
  ].filter((group) => group.items.length > 0));

  const paletteItems = createMemo<PaletteItem[]>(() => [
    ...(may("billing.spend")
      ? [{ id: "action:deploy", group: "actions", label: deployLabel(), keywords: "new create order server vps", run: () => navigate("/deploy") } satisfies PaletteItem]
      : []),
    {
      id: "action:credit",
      group: "actions",
      label: ui().addCredit,
      keywords: "top up recharge payment balance crédit",
      run: () => {
        window.location.href = dash("/?view=credit");
      },
    },
    { id: "action:theme", group: "actions", label: theme.isDark() ? ui().lightTheme : ui().darkTheme, keywords: "dark light theme mode sombre clair", run: theme.toggle },
    {
      id: "action:support",
      group: "actions",
      label: ui().contactSupport,
      keywords: "help aide email",
      run: () => {
        window.location.href = "mailto:support@kmerhosting.com";
      },
    },
    {
      id: "action:central",
      group: "actions",
      label: ui().openCustomerDashboard,
      keywords: "central account dash",
      run: () => {
        window.location.href = dash("/");
      },
    },
    ...paletteInstances().map(
      (instance): PaletteItem => ({
        id: `instance:${instance.id}`,
        group: "instances",
        label: instance.hostname,
        hint: [instance.planName, instance.status, instance.ipv4].filter(Boolean).join(", "),
        keywords: `${instance.ipv4 || ""} ${instance.status || ""}`,
        run: () => navigate(`/dashboard/instances/${encodeURIComponent(instance.id)}`),
      }),
    ),
    ...groups().flatMap((group) =>
      group.items.map((item): PaletteItem => ({ id: `page:${item.to}`, group: "pages", label: item.label, hint: group.title, run: () => navigate(item.to) })),
    ),
  ]);

  // One open/closed state per sidebar group; every group starts open, as Carbon's defaultExpanded.
  const [closedGroups, setClosedGroups] = createSignal<Set<number>>(new Set());
  const toggleGroup = (index: number) => {
    const next = new Set(closedGroups());
    if (next.has(index)) next.delete(index);
    else next.add(index);
    setClosedGroups(next);
  };

  const sideNavOpen = () => pinned() || sideNavExpanded();
  let sideNavRef: HTMLElement | undefined;

  const goTo = (event: MouseEvent, to: string) => {
    event.preventDefault();
    setAccountOpen(false);
    navigate(to);
  };

  return (
    <Theme theme={theme.theme()} class="kh-carbon kd-root">
      <header aria-label="KmerHosting" class="cds--header kd-header">
        <a data-kh-track="dashboard_shell.skip_main_content" class="cds--skip-to-content" href={`#${DASH_MAIN_ID}`} tabIndex={0}>
          {say("Skip to main content")}
        </a>
        <button data-kh-track="menu.toggle"
          type="button"
          class={`cds--header__action cds--header__menu-trigger cds--header__menu-toggle cds--header__menu-toggle__hidden${sideNavExpanded() ? " cds--header__action--active" : ""}`}
          aria-label={sideNavExpanded() ? ui().closeMenu : ui().openMenu}
          title={sideNavExpanded() ? ui().closeMenu : ui().openMenu}
          aria-expanded={sideNavExpanded()}
          onClick={toggleSideNav}
        >
          <Icon icon={sideNavExpanded() ? Close20 : Menu20} size={20} />
        </button>
        <A data-kh-track="dashboard_shell.home" href="/" class="cds--header__name kd-logo" aria-label={ui().home}>
          <img class="kd-logo__full" src={theme.isDark() ? "/brand/logo-inline-white.png" : "/brand/logo-inline-blue.png"} alt="" width={539} height={100} />
          {/* Phones: the K cloud mark only (carbon.scss). */}
          <img class="kd-logo__mark" src={theme.isDark() ? "/brand/logo-mark-white.png" : "/brand/logo-mark-blue.png"} alt="" width={246} height={230} />
        </A>
        <div class="cds--header__global">
          <button data-kh-track="header.search"
            type="button"
            class="cds--header__action kd-header-icon kd-search-action"
            aria-label={`${ui().searchDashboard} (${shortcutLabel()})`}
            title={`${ui().searchDashboard} (${shortcutLabel()})`}
            onClick={openPalette}
          >
            <Icon icon={Search20} size={20} />
          </button>
          <a data-kh-track="dashboard_shell.customer_dashboard" class="cds--header__action kd-header-link" href={dash("/")} title={copy().customerDashboard}>
            <Icon icon={Launch20} size={20} />
            <span>{copy().customerDashboard}</span>
          </a>
          <button data-kh-track="header.theme"
            type="button"
            class="cds--header__action kd-header-icon"
            aria-label={theme.isDark() ? ui().lightTheme : ui().darkTheme}
            title={theme.isDark() ? ui().lightTheme : ui().darkTheme}
            onClick={theme.toggle}
          >
            <Icon icon={theme.isDark() ? Light20 : Asleep20} size={20} />
          </button>
          <a data-kh-track="dashboard_shell.support" class="cds--header__action kd-header-icon" href="mailto:support@kmerhosting.com" aria-label={copy().support} title={copy().support}>
            <Icon icon={Headset20} size={20} />
          </a>
          <button data-kh-track="header.account"
            type="button"
            class={`cds--header__action kd-header-icon${accountOpen() ? " cds--header__action--active" : ""}`}
            aria-label={ui().accountMenu}
            title={ui().accountMenu}
            aria-expanded={accountOpen()}
            onClick={() => setAccountOpen(!accountOpen())}
          >
            <Show when={user()} fallback={<Icon icon={UserAvatar20} size={20} />}>
              {(current) => (
                <span class="kd-avatar" aria-hidden="true">
                  {initials(current())}
                </span>
              )}
            </Show>
          </button>
        </div>
        <div class={`cds--header-panel kd-account-panel${accountOpen() ? " cds--header-panel--expanded" : ""}`} onMouseLeave={() => setAccountOpen(false)}>
          <Show when={user()}>
            {(current) => (
              <div class="kd-account-panel__identity">
                <strong>{current().fullName || current().email.split("@")[0]}</strong>
                <span>{current().email}</span>
              </div>
            )}
          </Show>
          <ul class="cds--switcher" aria-label={ui().accountMenu}>
            {/* Profile and billing need an account. */}
            <Show when={user() !== null}>
              <li class="cds--switcher__item">
                <a data-kh-track="account_menu.profile" class="cds--switcher__item-link" href="/dashboard/profile" aria-label={ui().profile} tabIndex={accountOpen() ? 0 : -1} onClick={(event) => goTo(event, "/dashboard/profile")}>
                  <Icon icon={UserAvatar16} /> {ui().profile}
                </a>
              </li>
              <li class="cds--switcher__item">
                <a data-kh-track="account_menu.billing" class="cds--switcher__item-link" href="/dashboard/billing" aria-label={billingCopy().title} tabIndex={accountOpen() ? 0 : -1} onClick={(event) => goTo(event, "/dashboard/billing")}>
                  <Icon icon={Wallet16} /> {billingCopy().title}
                </a>
              </li>
            </Show>
            <li class="cds--switcher__item">
              <a data-kh-track="dashboard_shell.customer_dashboard_2" class="cds--switcher__item-link" href={dash("/")} aria-label={copy().customerDashboard ?? ""} tabIndex={accountOpen() ? 0 : -1}>
                <Icon icon={Launch16} /> {copy().customerDashboard}
              </a>
            </li>
            <li class="cds--switcher__item">
              <hr class="cds--switcher__item--divider" />
            </li>
            <li class="cds--switcher__item">
              <Show
                when={user() !== null}
                fallback={
                  <a data-kh-track="account_menu.sign_in" class="cds--switcher__item-link" href="/login" aria-label={currentHomeCopy().signIn} tabIndex={accountOpen() ? 0 : -1}>
                    <Icon icon={Login16} /> {currentHomeCopy().signIn}
                  </a>
                }
              >
                <button data-kh-track="account_menu.sign_out" type="button" class="cds--switcher__item-link" aria-label={ui().signOut} tabIndex={accountOpen() ? 0 : -1} onClick={() => void signOut()}>
                  <Icon icon={Logout16} /> {ui().signOut}
                </button>
              </Show>
            </li>
          </ul>
        </div>
        <Show when={compact()}>
          <div data-kh-track="menu.close" class={`cds--side-nav__overlay${sideNavExpanded() ? " cds--side-nav__overlay-active" : ""}`} onClick={() => sideNavExpanded() && toggleSideNav()} />
        </Show>
        <nav
          ref={sideNavRef}
          aria-label={copy().dashboardNavigation ?? "Dashboard"}
          class={`cds--side-nav__navigation cds--side-nav cds--side-nav--ux kd-sidenav${compact() ? "" : " cds--side-nav--rail"}${sideNavOpen() ? " cds--side-nav--expanded" : compact() ? " cds--side-nav--collapsed" : ""}`}
          onFocusOut={(event) => {
            // Compact screens: leaving the overlay with the keyboard closes it.
            const next = event.relatedTarget as Node | null;
            if (compact() && sideNavExpanded() && next && !sideNavRef?.contains(next)) toggleSideNav();
          }}
        >
          <Show when={!compact()}>
            {/* Open / close button at the top left of the sidebar. The rail does not open on hover. */}
            <div class="kd-sidenav-toggle">
              <button data-kh-track="menu.pin"
                type="button"
                class="kd-sidenav-toggle__btn"
                aria-expanded={pinned()}
                aria-label={pinned() ? ui().closeMenu : ui().openMenu}
                title={pinned() ? ui().closeMenu : ui().openMenu}
                onClick={() => {
                  chooseMode(pinned() ? "auto" : "pinned");
                  if (sideNavExpanded()) toggleSideNav();
                }}
              >
                <Icon icon={OpenPanelLeft20} size={20} />
              </button>
            </div>
          </Show>
          <ul class="cds--side-nav__items">
            <For each={groups()}>
              {(group, index) => {
                const groupActive = () => group.items.some((item) => isActive(location.pathname, item));
                const open = () => !closedGroups().has(index());
                return (
                  <>
                    <Show when={index() > 0}>
                      <li class="cds--side-nav__divider" role="separator" />
                    </Show>
                    <Show
                      when={!railCollapsed()}
                      fallback={
                        // Collapsed rail: the group icon is a link to the group's first page.
                        <li class="cds--side-nav__item cds--side-nav__item--icon">
                          <A data-kh-track="dashboard_shell.title_2"
                            href={group.items[0].to}
                            end
                            activeClass=""
                            inactiveClass=""
                            class={`cds--side-nav__link${groupActive() ? " cds--side-nav__link--current" : ""}`}
                            title={group.title}
                            aria-current={groupActive() ? "page" : undefined}
                          >
                            <div class="cds--side-nav__icon">
                              <Icon icon={group.icon} />
                            </div>
                            <span class="cds--side-nav__link-text">{group.title}</span>
                          </A>
                        </li>
                      }
                    >
                      <li class={`cds--side-nav__item cds--side-nav__item--icon${groupActive() && !open() ? " cds--side-nav__item--active" : ""}`}>
                        <button data-kh-track="dashboard_shell.title_3" type="button" class="cds--side-nav__submenu" aria-expanded={open()} onClick={() => toggleGroup(index())}>
                          <div class="cds--side-nav__icon">
                            <Icon icon={group.icon} />
                          </div>
                          <span class="cds--side-nav__submenu-title">{group.title}</span>
                          <div class="cds--side-nav__icon cds--side-nav__icon--small cds--side-nav__submenu-chevron">
                            <Icon icon={ChevronDown20} size={20} />
                          </div>
                        </button>
                        <ul class="cds--side-nav__menu">
                          <For each={group.items}>
                            {(item) => {
                              const active = () => isActive(location.pathname, item);
                              return (
                                <li class="cds--side-nav__menu-item">
                                  <A data-kh-track={menuKey(item.to)}
                                    href={item.to}
                                    end={Boolean(item.exact)}
                                    activeClass=""
                                    inactiveClass=""
                                    class={`cds--side-nav__link${active() ? " cds--side-nav__link--current" : ""}`}
                                    aria-current={active() ? "page" : undefined}
                                    onClick={() => {
                                      if (compact() && sideNavExpanded()) toggleSideNav();
                                    }}
                                  >
                                    <span class="cds--side-nav__link-text">
                                      <span class="kd-sidenav-item">
                                        <Icon icon={item.icon} class="kd-sidenav-item__icon" />
                                        <span>{item.label}</span>
                                      </span>
                                    </span>
                                  </A>
                                </li>
                              );
                            }}
                          </For>
                        </ul>
                      </li>
                    </Show>
                  </>
                );
              }}
            </For>
          </ul>
        </nav>
      </header>
      <CommandPalette open={paletteOpen()} items={paletteItems()} onClose={() => setPaletteOpen(false)} onOpened={loadPaletteInstances} />
      <main id={DASH_MAIN_ID} class="kd-main">
        <div class="kd-content">
          <AdminViewBanner />
          <MemberBanner account={user()} />
          <Show when={/^\/dashboard(\/instances|\/billing)?\/?$/.test(location.pathname)}>
            <RenewalCreditBanner />
          </Show>
          {/* First load: the page file is still on its way. */}
          <Suspense
            fallback={
              <div class="kd-stack" aria-busy="true">
                <PanelSkeleton lines={4} />
                <PanelSkeleton lines={3} />
              </div>
            }
          >
            {props.children}
          </Suspense>
        </div>
      </main>
    </Theme>
  );
}

export default DashboardShell;
