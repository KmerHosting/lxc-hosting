import { ManageCookiesButton } from "@/components/privacy-choices";
import { websiteUrl } from "@/lib/website-url";
import { say } from "@/portal-text";
import { DASH_ORIGIN } from "@/lib/app-urls";
import { A, useNavigate } from "@solidjs/router";
import { For, Show, createSignal, onCleanup, onMount } from "solid-js";
import { DropdownMenu } from "@kobalte/core/dropdown-menu";
import { LOCALES, isRtl, localeCookie, normalizeLocale, type KmerLocale } from "@/lib/locales";
import { Accordion, Button, CarbonLink, Column, Grid, IconTooltip, Select, TextInput, Theme, buttonClass } from "@/components/ui/carbon";
import { Icon } from "@/components/ui/icon";
import { currentHomeCopy } from "@/lxc-home-i18n";
import { siteShellCopy, type SiteShellCopy } from "@/site-shell-copy";
import { ScrollEffects } from "./ScrollEffects";
import { readSessionUser } from "@/lib/session-user";
import { signOut } from "@/lib/sign-out";
import { locale as pageLocale } from "@/locale";
import Close20 from "@carbon/icons/es/close/20";
import Email16 from "@carbon/icons/es/email/16";
import Menu20 from "@carbon/icons/es/menu/20";
import Translate20 from "@carbon/icons/es/translate/20";
import LogoGithub20 from "@carbon/icons/es/logo--github/20";
import LogoLinkedin20 from "@carbon/icons/es/logo--linkedin/20";
import LogoSlack20 from "@carbon/icons/es/logo--slack/20";
import LogoX20 from "@carbon/icons/es/logo--x/20";
import LogoYoutube20 from "@carbon/icons/es/logo--youtube/20";

export const MAIN_CONTENT_ID = "main-content";

type CurrentUser = { email: string; fullName?: string | null };

const NAV = [
  ["/pricing", "pricing"],
  ["/lxc", "lxcExplained"],
  ["/lxc-vs-kvm", "lxcVsKvm"],
  ["/distributions", "distributions"],
  ["/about", "about"],
  ["/contact", "contact"],
] as const;

// Signed-in visitor for the header (GET /api/auth/me), updated by the "yts:user-updated" event.
const [currentUser, setCurrentUser] = createSignal<CurrentUser | null | undefined>(undefined);
let userRequested = false;
function siteUser() {
  if (!userRequested && typeof window !== "undefined") {
    userRequested = true;
    void readSessionUser<CurrentUser>().then((user) => setCurrentUser(user ?? null));
    window.addEventListener("yts:user-updated", (event) =>
      setCurrentUser((current) => ({ ...current, ...(event as CustomEvent<CurrentUser>).detail }) as CurrentUser),
    );
  }
  return currentUser;
}

const [chosenLocale, setChosenLocale] = createSignal("en");

function applyLanguage(value: string) {
  document.documentElement.lang = value;
  document.documentElement.dir = isRtl(value) ? "rtl" : "ltr";
}

/** Sets the page language from the kh_locale cookie (else the browser) as soon as the header mounts. */
function initLanguage() {
  const initial = normalizeLocale(document.cookie.match(/(?:^|; )kh_locale=([^;]+)/)?.[1] || navigator.language) || "en";
  applyLanguage(initial);
  setChosenLocale(initial);
}

function changeLanguage(next: string) {
  setChosenLocale(next);
  applyLanguage(next);
  document.cookie = localeCookie(next as KmerLocale, window.location.hostname.endsWith("kmerhosting.com") ? ".kmerhosting.com" : undefined);
  void fetch("/api/profile/language", {
    method: "PATCH",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ locale: next }),
  });
  window.dispatchEvent(new CustomEvent("kmerhosting:language-change", { detail: next }));
}

function LanguageSelect(props: { id: string; menu?: boolean }) {
  const copy = () => currentHomeCopy();
  onMount(initLanguage);
  const label = () => {
    const current = LOCALES.find((item) => item.code === chosenLocale());
    return `${copy().language}: ${current?.nativeLabel || chosenLocale()}`;
  };
  return (
    <Show
      when={props.menu}
      fallback={
        <Select data-kh-track="language_select.language"
          id={props.id}
          label={copy().language}
          hideLabel
          inline
          size="lg"
          value={chosenLocale()}
          onChange={changeLanguage}
          options={LOCALES.map((item) => ({ value: item.code, text: `${item.flag} ${item.nativeLabel}` }))}
        />
      }
    >
      {/* All languages at once in two columns, anchored to the right edge so it stays on screen. */}
      <DropdownMenu placement="bottom-end" gutter={0}>
        {/* As Carbon's OverflowMenu: the trigger is an icon button with its label as tooltip. */}
        <IconTooltip label={label()}>
          {(tooltipId) => (
            <DropdownMenu.Trigger id={props.id} class="cds--overflow-menu cds--overflow-menu--lg kh-header__language-menu" aria-labelledby={tooltipId}>
              <Icon icon={Translate20} size={20} class="cds--overflow-menu__icon" label={label()} />
            </DropdownMenu.Trigger>
          )}
        </IconTooltip>
        <DropdownMenu.Portal>
          <DropdownMenu.Content class="cds--overflow-menu-options cds--overflow-menu-options--open cds--overflow-menu--flip cds--overflow-menu-options--lg kh-language-menu-options">
            <For each={LOCALES}>
              {(item) => (
                <DropdownMenu.Item data-kh-track="language_select.native_label"
                  as="li"
                  class={`cds--overflow-menu-options__option${item.code === chosenLocale() ? " cds--overflow-menu-options__option--disabled" : ""}`}
                  disabled={item.code === chosenLocale()}
                  onSelect={() => changeLanguage(item.code)}
                >
                  <span class="cds--overflow-menu-options__btn">
                    <span class="cds--overflow-menu-options__option-content">{`${item.flag} ${item.nativeLabel}`}</span>
                  </span>
                </DropdownMenu.Item>
              )}
            </For>
          </DropdownMenu.Content>
        </DropdownMenu.Portal>
      </DropdownMenu>
    </Show>
  );
}

function AccountActions() {
  const user = siteUser();
  const navigate = useNavigate();
  const copy = () => currentHomeCopy();
  return (
    <Show when={user() !== undefined}>
      <Show
        when={user()}
        fallback={
          <>
            <A data-kh-track="account_actions.sign" href="/login" class={buttonClass("ghost", "sm")}>
              {copy().signIn}
            </A>
            <A data-kh-track="account_actions.get_started" href="/register" class={buttonClass("primary", "sm")}>
              {copy().getStarted}
            </A>
          </>
        }
      >
        {(signedIn) => <ProfileMenu user={signedIn()} logout={signOut} go={(to) => navigate(to)} />}
      </Show>
    </Show>
  );
}

// Same profile menu as kmerhosting.com: a round initials button and a panel that opens right under
// the header, above everything else, and closes on outside click or Escape.
function ProfileMenu(props: { user: { fullName?: string | null; email?: string | null }; logout: () => Promise<void>; go: (to: string) => void }) {
  const copy = () => currentHomeCopy();
  const [open, setOpen] = createSignal(false);
  let root: HTMLDivElement | undefined;
  const name = () => props.user.fullName || props.user.email || copy().account;
  const initials = () =>
    name()
      .split(/[\s@._-]+/)
      .filter(Boolean)
      .slice(0, 2)
      .map((part: string) => part[0]?.toUpperCase())
      .join("") || "?";

  const onDown = (event: MouseEvent) => {
    if (open() && root && !root.contains(event.target as Node)) setOpen(false);
  };
  const onKey = (event: KeyboardEvent) => {
    if (open() && event.key === "Escape") setOpen(false);
  };
  onMount(() => {
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey);
    onCleanup(() => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey);
    });
  });
  const choose = (action: () => void) => () => {
    setOpen(false);
    action();
  };

  return (
    <div class="kh-profile" ref={root}>
      <button data-kh-track="profile_menu.account"
        type="button"
        class="kh-profile__button"
        aria-haspopup="menu"
        aria-expanded={open()}
        aria-label={`${copy().account}: ${name()}`}
        title={name()}
        onClick={() => setOpen((value) => !value)}
      >
        <span aria-hidden="true">{initials()}</span>
      </button>
      <Show when={open()}>
        <div class="kh-profile__panel" role="menu" aria-label={copy().account}>
          <div class="kh-profile__identity">
            <strong>{props.user.fullName || copy().account}</strong>
            <Show when={props.user.email}>
              <span>{props.user.email}</span>
            </Show>
          </div>
          <button data-kh-track="profile_menu.dashboard" type="button" role="menuitem" onClick={choose(() => props.go("/dashboard"))}>
            {copy().dashboard}
          </button>
          <button data-kh-track="profile_menu.billing" type="button" role="menuitem" onClick={choose(() => props.go("/dashboard/billing"))}>
            {copy().billing}
          </button>
          <button data-kh-track="profile_menu.profile_settings" type="button" role="menuitem" onClick={choose(() => props.go("/dashboard/profile"))}>
            {copy().profileSettings}
          </button>
          <button data-kh-track="profile_menu.sign_out" type="button" role="menuitem" class="kh-profile__signout" onClick={choose(() => void props.logout())}>
            {copy().signOut}
          </button>
        </div>
      </Show>
    </div>
  );
}

function HeaderMenuItems(props: { onNavigate?: () => void }) {
  const copy = () => currentHomeCopy();
  return (
    <For each={NAV}>
      {([to, key]) => (
        <li>
          <A data-kh-track="site_header.menu_link" href={to} class="cds--header__menu-item" activeClass="cds--header__menu-item--current" onClick={() => props.onNavigate?.()}>
            <span class="cds--text-truncate--end">{copy()[key]}</span>
          </A>
        </li>
      )}
    </For>
  );
}

export function SiteHeader() {
  const copy = () => currentHomeCopy();
  const [expanded, setExpanded] = createSignal(false);
  return (
    <Theme theme="g100">
      <header aria-label="VPS Hosting (LXC)" class="cds--header kh-header kh-carbon">
        <a data-kh-track="site_header.skip_main" class="cds--skip-to-content" href={`#${MAIN_CONTENT_ID}`} tabIndex={0}>
          {copy().skipToMain}
        </a>
        <button data-kh-track="site_header.menu_toggle"
          type="button"
          class={`cds--header__action cds--header__menu-trigger cds--header__menu-toggle cds--header__menu-toggle__hidden${expanded() ? " cds--header__action--active" : ""}`}
          aria-label={expanded() ? copy().close : copy().menu}
          title={expanded() ? copy().close : copy().menu}
          aria-expanded={expanded()}
          onClick={() => setExpanded(!expanded())}
        >
          <Icon icon={expanded() ? Close20 : Menu20} size={20} />
        </button>
        <A data-kh-track="site_header.vps_hosting_lxc" href="/" class="cds--header__name kh-header__logo" aria-label="VPS Hosting (LXC)">
          <img src="/brand/logo-white-transparent.png" alt="" width={28} height={28} />
        </A>
        <nav class="cds--header__nav" aria-label={copy().mainNavigation}>
          <ul class="cds--header__menu-bar">
            <HeaderMenuItems />
          </ul>
        </nav>
        <div class="cds--header__global">
          <div class="kh-header__language">
            <LanguageSelect id="kh-header-language" menu />
          </div>
          <div class="kh-header__account">
            <AccountActions />
          </div>
        </div>
        <div data-kh-track="site_header.menu_close" class={`cds--side-nav__overlay${expanded() ? " cds--side-nav__overlay-active" : ""}`} onClick={() => setExpanded(false)} />
        <nav
          class={`cds--side-nav__navigation cds--side-nav cds--side-nav--ux${expanded() ? " cds--side-nav--expanded" : " cds--side-nav--collapsed"}`}
          aria-label={copy().mainNavigation}
          aria-hidden={!expanded()}
          inert={!expanded()}
        >
          <ul class="cds--side-nav__items">
            <ul class="cds--side-nav__header-navigation cds--side-nav__header-divider">
              <HeaderMenuItems onNavigate={() => setExpanded(false)} />
            </ul>
            <li class="kh-side-nav__extras">
              <LanguageSelect id="kh-side-nav-language" />
              <AccountActions />
            </li>
          </ul>
        </nav>
      </header>
      {/* The UI shell header is fixed; this keeps page content from sliding under it. */}
      <div class="kh-header-spacer" aria-hidden="true" />
      <ScrollEffects />
    </Theme>
  );
}

// ---- Footer ----------------------------------------------------------------
// Same content and layout as the footer of kmerhosting.com (components/site-footer.tsx in
// KmerHosting/website). Pages that are relative links there point to kmerhosting.com from here.

// Product names, in the order of the website catalog. The translations are the ones of the website footer.
const SERVICES: [string, string][] = [
  ["Email Hosting", "email-hosting"],
  ["VPS Hosting (LXC)", "lxc-vps-hosting"],
  ["Free VPS", "free-vps"],
  ["VPS Hosting (KVM) (Out of stock)", "kvm-vps-hosting"],
  ["DirectAdmin Shared Hosting", "shared-hosting-directadmin"],
  ["cPanel Shared Hosting", "shared-hosting-cpanel"],
  ["Free Hosting", "free-hosting"],
  ["PHP Hosting", "php-hosting"],
  ["WordPress Hosting", "wordpress-hosting"],
  ["Node.js Hosting", "nodejs-hosting"],
  ["Python Hosting", "python-hosting"],
  ["Laravel Hosting", "laravel-hosting"],
  ["Database Hosting", "database-hosting"],
  ["SSL Certificates", "ssl-certificates"],
];

const SOCIAL_LINKS = [
  ["GitHub", "https://github.com/KmerHosting", LogoGithub20],
  ["YouTube", "https://www.youtube.com/@kmerhosting", LogoYoutube20],
  ["Slack", "https://kmerhostingworkspace.slack.com", LogoSlack20],
  ["LinkedIn", "https://www.linkedin.com/company/kmerhosting", LogoLinkedin20],
  ["X", "https://x.com/kmerhosting", LogoX20],
] as const;

// `external` links open in a new tab, as on the website; its own pages open in the same tab.
type FooterLink = { label: string; href: string; external?: boolean; status?: boolean };
type FooterGroupData = { title: string; links: FooterLink[] };

function footerGroups(copy: SiteShellCopy, locale: KmerLocale): FooterGroupData[] {
  const page = (label: string, path: string): FooterLink => ({
    label,
    href: websiteUrl(path, locale),
  });
  const external = (label: string, href: string): FooterLink => ({ label, href, external: true });

  return [
    {
      title: copy.services,
      links: [
        page(copy.vpsHostingLink, "/vps-hosting"),
        page(copy.resellerHostingLink, "/reseller-hosting"),
        page(copy.domainRegistrationLink, "/domain-registration"),
        ...SERVICES.map(([label, slug]) => page(say(label), `/services/${slug}`)),
      ],
    },
    {
      title: copy.resources,
      links: [
        page(copy.pricing, "/pricing"),
        page(copy.compare, "/compare"),
        external(copy.forum, "https://forum.kmerhosting.com"),
        external(copy.blog, "https://kmerhosting.com/blog"),
      ],
    },
    {
      title: copy.help,
      links: [
        page(copy.faq, "/faq"),
        page(copy.helpCenter, "/help"),
        page(copy.documentation, "/docs"),
        page(copy.support, "/support"),
        // The website opens its chat window here; this site has none, so it leads to support.
        page(copy.liveChat, "/support"),
      ],
    },
    {
      title: copy.company,
      links: [
        page(copy.aboutUs, "/about"),
        page(copy.partners, "/partners"),
        page(copy.affiliateProgram, "/affiliates"),
        page(copy.referralProgram, "/referral"),
        page(copy.infrastructureProviders, "/infrastructure"),
        page(copy.slaAvailability, "/sla"),
        { ...external(copy.systemStatus, "https://status.kmerhosting.com"), status: true },
        page(say("Sitemap"), "/sitemap"),
        page(copy.changelog, "/changelog"),
        { label: copy.contact, href: "mailto:hello@kmerhosting.com" },
        { label: copy.contactSales, href: "mailto:sales@kmerhosting.com?subject=Sales%20inquiry" },
        page(copy.careers, "/careers"),
        page(copy.security, "/security"),
      ],
    },
    {
      title: copy.developers,
      links: [
        page(copy.integrations, "/integrations"),
        external("MCP", "https://kmerhosting.com/docs/developer/mcp"),
        page("API", "/docs/developer/rest-api"),
        page("SDK", "/docs/developer/sdk"),
        page("CLI", "/docs/developer/cli"),
        external("GitHub", "https://github.com/KmerHosting"),
      ],
    },
    {
      title: copy.legal,
      links: [
        page(copy.privacy, "/privacy"),
        page(copy.terms, "/terms"),
        page(copy.refund, "/refund"),
        page(copy.cookie, "/cookies"),
        page(copy.aiUsage, "/ai-usage"),
        page(copy.trademarkGuidelines, "/trademark-guidelines"),
        page(copy.thirdPartyNotices, "/third-party-notices"),
      ],
    },
  ];
}

function FooterLinks(props: { group: FooterGroupData; statusLabel: string }) {
  return (
    <nav aria-label={props.group.title}>
      <ul class="kh-footer__links">
        <For each={props.group.links}>
          {(link) => (
            <li>
              <CarbonLink data-kh-track="site_footer.link"
                href={link.href}
                target={link.external ? "_blank" : undefined}
                rel={link.external ? "noreferrer" : undefined}
                aria-label={link.status ? `${link.label} — ${props.statusLabel}` : undefined}
              >
                <span class={link.status ? "kh-footer__status-link" : undefined}>
                  {link.label}
                  <Show when={link.status}>
                    <span class="kh-footer__status-dot" aria-hidden="true" />
                  </Show>
                </span>
              </CarbonLink>
            </li>
          )}
        </For>
      </ul>
    </nav>
  );
}

function FooterGroup(props: { group: FooterGroupData; statusLabel: string }) {
  return (
    <div class="kh-footer__group">
      <div class="kh-footer__group-desktop">
        <h2 class="kh-footer__heading">{props.group.title}</h2>
        <FooterLinks group={props.group} statusLabel={props.statusLabel} />
      </div>
      <Accordion data-kh-track="site_footer.group" class="kh-footer__group-mobile" size="lg" items={[{ title: props.group.title, content: <FooterLinks group={props.group} statusLabel={props.statusLabel} /> }]} />
    </div>
  );
}

export function SiteFooter() {
  const [emailError, setEmailError] = createSignal(false);
  const locale = () => (normalizeLocale(pageLocale()) || "en") as KmerLocale;
  const copy = () => siteShellCopy(locale());
  // Same column order as kmerhosting.com: services + developers, legal + resources, company + help.
  const columns = () => {
    const groups = footerGroups(copy(), locale());
    return [
      [groups[0], groups[4]],
      [groups[5], groups[1]],
      [groups[3], groups[2]],
    ];
  };

  const subscribe = (event: SubmitEvent) => {
    event.preventDefault();
    const email = String(new FormData(event.currentTarget as HTMLFormElement).get("email") || "")
      .trim()
      .toLowerCase();
    if (!/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email) || email.length > 254) {
      setEmailError(true);
      return;
    }
    setEmailError(false);
    window.open(`${DASH_ORIGIN}/newsletter/#email=${encodeURIComponent(email)}`, "_blank", "noopener,noreferrer");
  };

  return (
    <Theme theme="g100">
      <footer class="kh-footer kh-carbon" aria-label={copy().footer}>
        <div class="kh-footer__groups">
          <Grid>
            <Column sm={4} md={8} lg={4} class="kh-footer__brand">
              <CarbonLink data-kh-track="site_footer.kmerhosting" href={websiteUrl("/", locale())} class="kh-footer__logo" aria-label={`KmerHosting ${copy().home}`}>
                <img src="/brand/logo-white-transparent.png" alt="" width={36} height={36} />
              </CarbonLink>
              <div class="kh-footer__newsletter">
                <p class="kh-footer__newsletter-title">{copy().newsletter}</p>
                <p class="kh-footer__newsletter-copy">{copy().newsletterIntro}</p>
                <form class="kh-footer__form" onSubmit={subscribe} novalidate>
                  <TextInput
                    id="footer-newsletter-email"
                    name="email"
                    type="email"
                    autocomplete="email"
                    size="sm"
                    required
                    label={copy().emailAddress}
                    invalid={emailError()}
                    invalidText={copy().invalidEmail}
                  />
                  <Button data-kh-track="site_footer.subscribe" type="submit" size="sm" icon={Email16}>
                    {copy().subscribe}
                  </Button>
                </form>
              </div>
              {/* Social links and copyright live with the brand, instead of a separate bottom bar. */}
              <div class="kh-footer__brand-meta">
                <div class="kh-footer__socials" aria-label={copy().socialLinks} role="group">
                  <For each={SOCIAL_LINKS}>
                    {([label, href, icon]) => (
                      <CarbonLink data-kh-track="site_footer.follow_kmer_hosting" href={href} target="_blank" rel="noreferrer" aria-label={`KmerHosting — ${label}`} title={`${copy().followKmerHosting} — ${label}`}>
                        <Icon icon={icon} size={20} />
                      </CarbonLink>
                    )}
                  </For>
                </div>
                <ManageCookiesButton class="kh-footer__cookies" />
                <p class="kh-footer__copyright">
                  © {new Date().getFullYear()} KmerHosting. {copy().allRightsReserved}
                </p>
              </div>
            </Column>
            <Column sm={4} md={8} lg={12}>
              <div class="kh-footer__columns">
                <For each={columns()}>
                  {(stack) => (
                    <div class="kh-footer__stack">
                      <For each={stack}>{(group) => <FooterGroup group={group} statusLabel={copy().liveStatusPage} />}</For>
                    </div>
                  )}
                </For>
              </div>
            </Column>
          </Grid>
        </div>
        {/* Large wordmark that rises into place as the visitor reaches the bottom of the page. */}
        <p class="kh-footer__mark" aria-hidden="true">
          KmerHosting
        </p>
      </footer>
    </Theme>
  );
}
