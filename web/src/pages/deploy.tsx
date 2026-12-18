import { For, Match, Show, Switch, createEffect, createMemo, createSignal, onCleanup, type JSX } from "solid-js";
import { useLocation, useNavigate } from "@solidjs/router";
import { DashboardShell } from "@/components/dashboard/DashboardShell";
import { PageHeader, Panel, money } from "@/components/dashboard/ui";
import { billingPeriods, billingTotal, managedMonthlyPrice, plans, distributions, supportLabel, codename, withCodename, type BillingMonths } from "@/data/plans";
import { ActionableNotification, Button, InlineNotification, Modal, ProgressIndicator, RadioButtonGroup, Select, Tag, TextArea, TileGroup } from "@/components/ui/carbon";
import { Icon } from "@/components/ui/icon";
import { AppCatalogPicker, AppChoiceDetails, isAppSelectable } from "@/components/apps/AppCatalogPicker";
import { DomainChoice, dnsCheck, domainInputKey } from "@/components/apps/DomainChoice";
import { appFit, findApp, PLAN_RESOURCES } from "@/data/apps";
import { interpolateApps, currentAppsCopy } from "@/lxc-apps-i18n";
import { parseDeploySearch, searchObject, stringifySearch } from "@/lib/deploy-search";
import { freeGrants } from "@/lib/free-grants";
import { currentOfferCopy } from "@/lib/offer-copy";
import { currentProvisionCopy } from "@/lxc-provision-i18n";
import { currentLxcCopy } from "@/i18n";
import { scrollToStep } from "@/lib/step-scroll";
import { regionLabel } from "@/lib/region";
import { currentExtraPortsLabel } from "@/extra-ports-i18n";
import { setHead } from "@/lib/head";
import { ServerLocation } from "@/components/ServerLocation";
import { useHosts } from "@/lib/hosts";
import { OsHeavyNotice } from "@/components/OsHeavyNotice";
import { currentHostsCopy } from "@/lxc-hosts-i18n";
import ChevronLeft16 from "@carbon/icons/es/chevron--left/16";
import ChevronRight16 from "@carbon/icons/es/chevron--right/16";
import WarningFilled16 from "@carbon/icons/es/warning--filled/16";

type PlanCode = (typeof plans)[number]["code"];

export default function Deploy() {
  setHead({
    meta: [
      { title: "Deploy a server — YourTinyServer" },
      { name: "description", content: "Pick a plan, region, and Linux distribution — your LXC server is ready in under a minute." },
      { name: "robots", content: "noindex" },
    ],
  });
  const location = useLocation();
  // An invalid plan or app throws a 400 that the root error boundary shows (TanStack's validateSearch).
  const search = createMemo(() => parseDeploySearch(searchObject(location.search)));
  const hostnameTimestamp = timestampForInstanceName();
  const copy = () => currentProvisionCopy();
  const portSpeed = () => (currentLxcCopy() as Record<string, string>).portSpeed;
  const portsLabel = () => currentExtraPortsLabel();
  const appsCopy = () => currentAppsCopy();
  const navigate = useNavigate();
  const [selected, setSelected] = createSignal<PlanCode>((search().plan ?? "t2g") as PlanCode);
  const [distro, setDistro] = createSignal(distributions.find((distribution) => distribution.support === "Recommended")?.name ?? distributions[0].name);
  const [sshKey, setSshKey] = createSignal("");
  const [hostId, setHostId] = createSignal<string | undefined>(undefined);
  const hostList = useHosts();
  const hostName = () => hostList()?.find((h) => h.id === hostId())?.name;
  const [billingMonths, setBillingMonths] = createSignal<BillingMonths>(1);
  const [managed, setManaged] = createSignal(false);
  const [summaryOpen, setSummaryOpen] = createSignal(false);
  // The order is split in steps: plan, system, apps, then settings. The summary stays beside them.
  const [step, setStep] = createSignal(0);
  // Furthest step reached with Next. Checkout opens only once every step was gone through.
  const [reached, setReached] = createSignal(0);
  let stepsRef: HTMLDivElement | undefined;
  scrollToStep(step, () => stepsRef);
  const [checkoutWarning, setCheckoutWarning] = createSignal(false);
  const goToStep = (index: number) => {
    setStep(index);
    setReached((value) => Math.max(value, index));
    setCheckoutWarning(false);
  };
  const [appSlug, setAppSlug] = createSignal<string | null>(findApp(search().app)?.slug ?? null);
  // Address of the app: free KmerHosting subdomain, or the customer's own domain once its DNS
  // points to the shared IPv4 of the host (POST /api/domains/check). The order API checks again.
  const [appOwnDomain, setAppOwnDomain] = createSignal(false);
  const [appDomain, setAppDomain] = createSignal("");
  const [hostIp, setHostIp] = createSignal("");
  const appDns = dnsCheck("/api/domains/check");

  // A free offer covers the plan as is: its own number of months, self-managed, nothing to pay.
  const offer = () => currentOfferCopy();
  const grants = freeGrants();
  const [useOffer, setUseOffer] = createSignal(search().free === true);
  const grant = () => grants()?.find((item) => item.planCode === selected()) ?? null;
  const otherGrant = () => (grant() ? null : (grants()?.find((item) => plans.some((p) => p.code === item.planCode)) ?? null));
  const freeMode = () => Boolean(grant() && useOffer());
  const months = () => (freeMode() ? grant()!.freeMonths : billingMonths()) as BillingMonths;
  const isManaged = () => (freeMode() ? false : managed());
  // Arriving to claim without naming an offered plan: select the offered one.
  createEffect(() => {
    const list = grants();
    if (search().free === true && !search().plan && list?.[0]) setSelected(list[0].planCode as PlanCode);
  });

  const plan = () => plans.find((p) => p.code === selected())!;
  const selectedDistribution = () => distributions.find((distribution) => distribution.name === distro())!;
  const region = "DE-FRA";
  const hostname = makeHostname(selected(), hostnameTimestamp);
  const monthlyPrice = () => (freeMode() ? 0 : managedMonthlyPrice(plan().price, isManaged()));
  const total = () => (freeMode() ? 0 : billingTotal(plan().price, months(), isManaged()));
  const resources = () => PLAN_RESOURCES[plan().code];
  const chosenApp = () => findApp(appSlug());
  const ownDomainBlocked = () => Boolean(chosenApp() && appOwnDomain() && !appDns.verified(appDomain()));
  const chosenAppDomain = () => (chosenApp() && appOwnDomain() && !ownDomainBlocked() ? domainInputKey(appDomain()) : "");
  const appAddressLabel = () => chosenAppDomain() || appsCopy().modeFree;

  // A smaller plan or another distribution can make the chosen app unavailable: fall back to None.
  createEffect(() => {
    const slug = appSlug();
    if (slug && !isAppSelectable(slug, resources(), distro())) setAppSlug(null);
  });

  // The address the app's A record must point to, shown in the DNS steps.
  createEffect(() => {
    if (!chosenApp() || !appOwnDomain() || hostIp()) return;
    let cancelled = false;
    fetch("/api/domains/check")
      .then((response) => (response.ok ? response.json() : null))
      .then((result) => {
        if (!cancelled && typeof result?.expected === "string") setHostIp(result.expected);
      })
      .catch(() => null);
    onCleanup(() => {
      cancelled = true;
    });
  });

  const stepsDone = () => reached() >= orderSteps.length - 1;
  const checkoutReady = () => stepsDone() && !ownDomainBlocked();

  function openReview() {
    if (!stepsDone()) {
      setCheckoutWarning(true);
      return;
    }
    if (ownDomainBlocked()) {
      document.getElementById("deploy-app-domain")?.focus();
      return;
    }
    setSummaryOpen(true);
  }

  function proceed() {
    if (ownDomainBlocked()) return;
    // appDomain is only sent once its DNS check passed; checkout passes it on to POST /api/orders.
    const checkoutSearch: Record<string, unknown> = {
      plan: selected(),
      region,
      distro: distro(),
      hostname,
      sshKey: sshKey(),
      ...(hostId() ? { hostId: hostId() } : {}),
      months: months(),
      managed: isManaged(),
      // Offers not read yet: keep what the link asked for, checkout reads them again.
      free: grants() ? freeMode() : search().free === true,
      app: chosenApp()?.slug,
      ...(chosenAppDomain() ? { appDomain: chosenAppDomain() } : {}),
    };
    navigate(`/checkout${stringifySearch(checkoutSearch)}`);
  }

  const summaryRows = createMemo(() => {
    const c = copy();
    const apps = appsCopy();
    const app = chosenApp();
    const rows: Array<[string, JSX.Element]> = [
      [c.planLabel, `${plan().name} · ${plan().vcpu} vCPU, ${plan().ram} RAM, ${plan().ssd} SSD`],
      [stripStep(c.billingPeriod), `${months()} ${months() > 1 ? c.months : c.month}`],
      [stripStep(c.management), isManaged() ? `${c.managed} (+20%)` : c.selfManaged],
      [stripStep(c.region), regionLabel(region)],
      ...(hostName() ? ([[currentHostsCopy().serverLocation, hostName()]] as Array<[string, JSX.Element]>) : []),
      [stripStep(c.operatingSystem), distro()],
      [stripStep(c.instanceName), <code>{hostname}</code>],
      [apps.summaryApp, app ? `${app.name} (${interpolateApps(apps.byProvider, { provider: app.provider })})` : apps.none],
    ];
    if (app) rows.push([apps.appAddressTitle, ownDomainBlocked() ? apps.modeOwn : appAddressLabel()]);
    return rows;
  });

  const summaryList = (extra?: JSX.Element) => (
    <dl class="kd-dl kd-dl--compact">
      <For each={summaryRows()}>
        {([label, value]) => (
          <div>
            <dt>{label}</dt>
            <dd>{value}</dd>
          </div>
        )}
      </For>
      {extra}
    </dl>
  );

  const nextButton = () => (
    <Button icon={ChevronRight16} onClick={() => goToStep(step() + 1)}>
      {`Next: ${orderSteps[step() + 1]}`}
    </Button>
  );

  return (
    <DashboardShell>
      <PageHeader title={copy().deploy} />
      <div class="kd-split kd-order kd-order--summary-steps">
        <div class="kd-stack" ref={stepsRef}>
          <ProgressIndicator
            class="kd-steps"
            steps={orderSteps}
            current={step()}
            spaceEqually
            // Steps already reached can be reopened; the next ones open with Next.
            canSelect={(index) => index <= reached()}
            onSelect={goToStep}
          />

          <Show when={grant() && freeMode()}>
            <InlineNotification
              kind="success"
              lowContrast
              hideCloseButton
              title={offer().freeOfferTitle.replace("{{campaign}}", grant()!.campaignTitle)}
              subtitle={offer().freeOfferBody.replace("{{months}}", String(grant()!.freeMonths))}
            />
          </Show>
          <Show when={grant() && !freeMode()}>
            <ActionableNotification
              kind="success"
              lowContrast
              inline
              hideCloseButton
              title={offer().freeOfferAvailable.replace("{{plan}}", plan().name).replace("{{months}}", String(grant()!.freeMonths))}
              actionLabel={offer().useFreeOffer}
              onAction={() => setUseOffer(true)}
            />
          </Show>
          <Show when={otherGrant()}>
            {(other) => (
              <ActionableNotification
                kind="success"
                lowContrast
                inline
                hideCloseButton
                title={offer()
                  .freeOfferAvailable.replace("{{plan}}", plans.find((p) => p.code === other().planCode)!.name)
                  .replace("{{months}}", String(other().freeMonths))}
                actionLabel={offer().useFreeOffer}
                onAction={() => {
                  setSelected(other().planCode as PlanCode);
                  setUseOffer(true);
                }}
              />
            )}
          </Show>
          <Show when={search().free === true && grants() && !grant() && !otherGrant()}>
            <InlineNotification kind="warning" lowContrast hideCloseButton title={offer().noFreeOffer} />
          </Show>

          <Switch>
            <Match when={step() === 0}>
              <Panel title={stripStep(copy().choosePlan)}>
                <TileGroup
                  name="instance-plan"
                  legend={stripStep(copy().choosePlan)}
                  class="kd-plan-grid"
                  value={selected()}
                  onChange={setSelected}
                  options={plans.map((option) => ({
                    value: option.code,
                    class: "kd-plan-tile",
                    content: (
                      <>
                        <strong class="kd-plan-tile__name">{option.name}</strong>
                        <span class="kd-plan-tile__price">
                          {money(option.price)}
                          <span class="kd-muted">/{copy().month}</span>
                        </span>
                        <span class="kd-muted">
                          {option.vcpu} vCPU · {option.ram} RAM · {option.ssd} SSD
                        </span>
                        <span class="kd-muted">
                          {option.traffic} traffic · {portSpeed()} · {portsLabel()(option.ports)}
                        </span>
                      </>
                    ),
                  }))}
                />
              </Panel>
              <Panel title={stripStep(copy().billingPeriod)}>
                <Select
                  id="billing-period"
                  label={copy().periodLabel}
                  value={String(months())}
                  disabled={freeMode()}
                  onChange={(value) => setBillingMonths(Number(value) as BillingMonths)}
                  helper="Automatic renewals use this period. You can change it before the next renewal."
                  options={billingPeriods.map((period) => ({
                    value: String(period.months),
                    text: `${period.label} · $${billingTotal(plan().price, period.months, isManaged()).toFixed(2)}`,
                  }))}
                />
              </Panel>
              <Panel title={stripStep(copy().management)} description="Managed LXC adds KmerHosting assistance for operating system and core service administration.">
                <RadioButtonGroup
                  legend={<span class="cds--visually-hidden">{stripStep(copy().management)}</span>}
                  name="management"
                  orientation="vertical"
                  value={isManaged() ? "managed" : "self"}
                  onChange={(value) => setManaged(value === "managed")}
                  options={[
                    { id: "management-self", value: "self", disabled: freeMode(), label: `${copy().selfManaged} · $${plan().price.toFixed(2)}/${copy().month}` },
                    {
                      id: "management-managed",
                      value: "managed",
                      disabled: freeMode(),
                      label: `${copy().managed} · $${managedMonthlyPrice(plan().price, true).toFixed(2)}/${copy().month} (+20%)`,
                    },
                  ]}
                />
              </Panel>
            </Match>

            <Match when={step() === 1}>
              <Panel title={stripStep(copy().operatingSystem)}>
                <TileGroup
                  name="os-family"
                  legend={stripStep(copy().operatingSystem)}
                  class="kd-os-grid"
                  value={osFamily(distro())}
                  onChange={(family) => {
                    const versions = distributions.filter((item) => osFamily(item.name) === family);
                    const pick = versions.find((item) => item.support === "Recommended") ?? versions[0];
                    if (pick) setDistro(pick.name);
                  }}
                  options={osFamilies.map((family) => ({
                    value: family,
                    class: "kd-os-tile",
                    content: (
                      <>
                        <img class={`kd-os-tile__logo${osLogo(family).mono ? " kd-os-tile__logo--mono" : ""}`} src={osLogo(family).src} alt="" width="32" height="32" />
                        <span>{family}</span>
                      </>
                    ),
                  }))}
                />
                <Select
                  id="linux-distribution"
                  label="Version"
                  value={distro()}
                  onChange={setDistro}
                  options={distributions
                    .filter((distribution) => osFamily(distribution.name) === osFamily(distro()))
                    .map((distribution) => ({ value: distribution.name, text: `${withCodename(distribution.name)}${codename(distribution.name) ? "" : ` · ${distribution.release}`} · ${supportLabel(distribution.support)}` }))}
                />
                <div class="kd-order-choice">
                  <div class="kd-order-choice__head">
                    <strong>{selectedDistribution().name}</strong>
                    <Show when={codename(selectedDistribution().name)}>
                      <span class="kd-muted">{"\u201c"}{codename(selectedDistribution().name)}{"\u201d"}</span>
                    </Show>
                    <Tag size="sm" type={selectedDistribution().support === "Recommended" ? "green" : "gray"} class="kd-tag">
                      {supportLabel(selectedDistribution().support)}
                    </Tag>
                  </div>
                  <p>{selectedDistribution().description}</p>
                  <span class="kd-muted">
                    Release {selectedDistribution().release}, {selectedDistribution().variant}, {selectedDistribution().source}. Best for: {selectedDistribution().useCases.join(", ")}
                  </span>
                </div>
                <OsHeavyNotice distro={distro()} ramMb={resources().ramMb} />
              </Panel>
            </Match>

            <Match when={step() === 2}>
              <Panel title={appsCopy().sectionTitle} description={appsCopy().sectionHelp}>
                <AppCatalogPicker copy={appsCopy()} value={appSlug()} onChange={setAppSlug} resources={resources()} distribution={distro()} />
                <Show when={chosenApp()}>
                  {(app) => (
                    <div class="kd-order-choice kd-order-app">
                      <AppChoiceDetails app={app()} copy={appsCopy()} fit={appFit(app(), resources())} />
                      <div class="kd-order-app__address">
                        <h3 class="kd-order-app__title">{appsCopy().appAddressTitle}</h3>
                        <DomainChoice
                          idPrefix="deploy-app"
                          copy={appsCopy()}
                          own={appOwnDomain()}
                          onOwnChange={setAppOwnDomain}
                          domain={appDomain()}
                          onDomainChange={setAppDomain}
                          dns={appDns}
                          ip={hostIp()}
                          freeHelp={appsCopy().appFreeHelp}
                          ownLastStep={appsCopy().ownStep3App}
                        />
                      </div>
                    </div>
                  )}
                </Show>
              </Panel>
            </Match>

            <Match when={step() === 3}>
              <Panel title={stripStep(copy().region)}>
                <div class="kd-order-choice">
                  <strong>{regionLabel(region)}</strong>
                  <span class="kd-muted">Servers run in Frankfurt for now. We are opening more datacenters step by step.</span>
                </div>
              </Panel>
              <Panel title={currentHostsCopy().serverLocation}>
                <ServerLocation plan={selected()} hostId={hostId()} onChange={setHostId} name="deploy-host" />
              </Panel>
              <Panel title={stripStep(copy().instanceName)} description="Generated automatically. The LXD instance name and hostname will match.">
                <div class="kd-order-choice">
                  <code>{hostname}</code>
                </div>
              </Panel>
              <Panel title={stripStep(copy().sshKey)}>
                <TextArea
                  id="deploy-ssh-key"
                  label={stripStep(copy().sshKey)}
                  hideLabel
                  rows={4}
                  placeholder="ssh-ed25519 AAAA..."
                  value={sshKey()}
                  onValue={setSshKey}
                  helper="If you don't add a key, we'll email you a temporary root password."
                />
              </Panel>
            </Match>
          </Switch>

          <div class="kd-steps-nav">
            <Show when={step() > 0} fallback={<span />}>
              <Button kind="secondary" icon={ChevronLeft16} onClick={() => goToStep(step() - 1)}>
                {copy().back}
              </Button>
            </Show>
            <Show
              when={step() < orderSteps.length - 1}
              fallback={
                <Button icon={ChevronRight16} onClick={openReview} aria-disabled={!checkoutReady() || undefined}>
                  {copy().continueCheckout}
                </Button>
              }
            >
              {nextButton()}
            </Show>
          </div>
        </div>

        <aside class="kd-order-aside">
          <Panel title={copy().orderSummary}>
            {summaryList()}
            <div class="kd-order-total">
              <span class="kd-order-total__value">{money(total())}</span>
              <span class="kd-muted">
                {money(monthlyPrice())}/{copy().month} · {months()} {months() > 1 ? copy().months : copy().month}
              </span>
            </div>
            {/* Wide screens: the summary stays on screen, so it carries the step buttons. The main
                button keeps its place from step to step; Back sits under it. */}
            <div class="kd-order-actions kd-order-steps">
              <Show
                when={step() < orderSteps.length - 1}
                fallback={
                  <Button class={`kd-order-cta${checkoutReady() ? "" : " kd-order-cta--locked"}`} icon={ChevronRight16} onClick={openReview} aria-disabled={!checkoutReady() || undefined}>
                    {copy().continueCheckout}
                  </Button>
                }
              >
                {nextButton()}
              </Show>
              {/* On the first step Back keeps its place, hidden, so the main button does not move. */}
              <Button
                kind="secondary"
                icon={ChevronLeft16}
                onClick={() => goToStep(step() - 1)}
                class={step() === 0 ? "kd-order-steps__back--hidden" : undefined}
                aria-hidden={step() === 0 || undefined}
                tabIndex={step() === 0 ? -1 : undefined}
                disabled={step() === 0}
              >
                {copy().back}
              </Button>
            </div>
            {/* Narrow screens (steps are under the form): looks disabled until every step is done,
                but stays clickable to explain why. */}
            <Button
              class={`kd-order-cta kd-order-checkout${checkoutReady() ? "" : " kd-order-cta--locked"}`}
              icon={ChevronRight16}
              onClick={openReview}
              aria-disabled={!checkoutReady() || undefined}
            >
              {copy().continueCheckout}
            </Button>
            <Show when={checkoutWarning() && !stepsDone()}>
              <InlineNotification
                kind="warning"
                lowContrast
                hideCloseButton
                role="alert"
                title="Finish every step first."
                subtitle={`Go through ${orderSteps.join(", ")} with Next, then continue to checkout. You are on ${orderSteps[step()]}.`}
              />
            </Show>
            <Show when={ownDomainBlocked()}>
              <p class="kd-order-blocked" id="deploy-checkout-blocked" role="status">
                <Icon icon={WarningFilled16} />
                {appsCopy().checkoutDnsRequired}
              </p>
            </Show>
          </Panel>
        </aside>
      </div>

      <Show when={summaryOpen()}>
        <Modal heading={copy().review} label={copy().confirm} primaryText={copy().continueCheckout} secondaryText={copy().back} onClose={() => setSummaryOpen(false)} onPrimary={proceed} size="sm">
          {summaryList(
            <>
              <div>
                <dt>{stripStep(copy().sshKey)}</dt>
                <dd>{sshKey().trim() ? copy().provided : copy().temporaryPassword}</dd>
              </div>
              <div>
                <dt>Total</dt>
                <dd>
                  <strong>{money(total())}</strong>
                </dd>
              </div>
            </>,
          )}
        </Modal>
      </Show>
    </DashboardShell>
  );
}

const orderSteps = ["Plan", "System", "Apps", "Settings"];

// Families of the distribution list, in catalog order, each with its real logo when one exists.
const familyPrefixes = [
  "Ubuntu",
  "Debian",
  "Alpine",
  "Rocky Linux",
  "AlmaLinux",
  "CentOS Stream",
  "Fedora",
  "Amazon Linux",
  "Arch Linux",
  "Gentoo Linux",
  "Oracle Linux",
  "openEuler",
  "openSUSE",
  "Devuan",
  "Linux Mint",
  "ALT Linux",
  "Slackware",
  "Void Linux",
  "OpenWrt",
  "Kali Linux",
];
function osFamily(name: string) {
  return familyPrefixes.find((prefix) => name.startsWith(prefix)) ?? name;
}
const osFamilies = Array.from(new Set(distributions.map((item) => osFamily(item.name))));
const osLogoFiles: Record<string, { file: string; mono?: boolean }> = {
  Ubuntu: { file: "ubuntu" },
  Debian: { file: "debian" },
  Alpine: { file: "alpinelinux" },
  "Rocky Linux": { file: "rockylinux" },
  AlmaLinux: { file: "almalinux", mono: true },
  "CentOS Stream": { file: "centos" },
  Fedora: { file: "fedora" },
  "Amazon Linux": { file: "amazonwebservices", mono: true },
  "Arch Linux": { file: "archlinux" },
  "Gentoo Linux": { file: "gentoo" },
  "Oracle Linux": { file: "oracle" },
  openSUSE: { file: "opensuse" },
  "Linux Mint": { file: "linuxmint" },
  Slackware: { file: "slackware", mono: true },
  "Void Linux": { file: "voidlinux" },
  OpenWrt: { file: "openwrt" },
  "Kali Linux": { file: "kalilinux" },
};
function osLogo(family: string) {
  const logo = osLogoFiles[family] ?? { file: "linux", mono: true };
  return { src: `/os-logos/${logo.file}.svg`, mono: Boolean(logo.mono) };
}

// Section titles carry their step number ("2. Billing period"); labels inside lists don't.
function stripStep(label: string) {
  return label.replace(/^\d+\.\s*/, "");
}

function makeHostname(_planCode: string, token: string) {
  return token;
}

function timestampForInstanceName() {
  return crypto.randomUUID().replace(/-/g, "").slice(0, 6);
}
