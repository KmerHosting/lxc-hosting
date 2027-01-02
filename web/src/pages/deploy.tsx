import { planSelect } from "@/lib/usage";
import { say } from "@/portal-text";
import { For, Match, Show, Switch, createEffect, createMemo, createSignal, onCleanup, type JSX } from "solid-js";
import { useLocation, useNavigate } from "@solidjs/router";
import { DashboardShell } from "@/components/dashboard/DashboardShell";
import { PageHeader, Panel, money } from "@/components/dashboard/ui";
import { billingPeriods, billingTotal, managedMonthlyPrice, plans, distributions, type BillingMonths } from "@/data/plans";
import { ActionableNotification, Button, InlineNotification, Modal, ProgressIndicator, RadioButtonGroup, Select, TextArea, TileGroup } from "@/components/ui/carbon";
import { Icon } from "@/components/ui/icon";
import { AppCatalogPicker, AppChoiceDetails, isAppSelectable } from "@/components/apps/AppCatalogPicker";
import { DomainChoice, dnsCheck, domainInputKey } from "@/components/apps/DomainChoice";
import { appFit, findApp, PLAN_RESOURCES } from "@/data/apps";
import { interpolateApps, currentAppsCopy } from "@/lxc-apps-i18n";
import { parseDeploySearch, searchObject, stringifySearch } from "@/lib/deploy-search";
import { freeGrants } from "@/lib/free-grants";
import { currentOfferCopy } from "@/lib/offer-copy";
import { currentCheckoutCopy, currentProvisionCopy, monthsLabel } from "@/lxc-provision-i18n";
import { currentLxcCopy } from "@/i18n";
import { scrollToStep } from "@/lib/step-scroll";
import { regionLabel } from "@/lib/region";
import { currentExtraPortsLabel } from "@/extra-ports-i18n";
import { setHead } from "@/lib/head";
import { ServerLocation } from "@/components/ServerLocation";
import { useBackupsAtCheckout, useHosts, useStorageAtCheckout } from "@/lib/hosts";
import { backupMonthlyPrice } from "@/lib/backup-price";
import { MAX_STORAGE_BLOCKS, STORAGE_BLOCK_GB, storagePrice, withStorage } from "@/lib/order-storage";
import { currentMiscCopy } from "@/lxc-misc-i18n";
import { OsPicker } from "@/components/OsPicker";
import { currentHostsCopy } from "@/lxc-hosts-i18n";
import { currentOrderCopy, stripStep } from "@/lxc-order-i18n";
import ChevronLeft16 from "@carbon/icons/es/chevron--left/16";
import ChevronRight16 from "@carbon/icons/es/chevron--right/16";
import WarningFilled16 from "@carbon/icons/es/warning--filled/16";
import { portalFetch } from "@/lib/portal-fetch";
import { quotePromo, type PromoAnswer } from "@/lib/promo-quote";

type PlanCode = (typeof plans)[number]["code"];

export default function Deploy() {
  setHead(() => ({
    meta: [
      { title: `${currentProvisionCopy().deploy} — KmerHosting` },
      { name: "robots", content: "noindex" },
    ],
  }));
  const location = useLocation();
  // An invalid plan or app throws a 400 that the root error boundary shows (TanStack's validateSearch).
  const search = createMemo(() => parseDeploySearch(searchObject(location.search)));
  const hostnameTimestamp = timestampForInstanceName();
  const copy = () => currentProvisionCopy();
  const order = () => currentOrderCopy();
  const orderSteps = () => [order().stepPlan, order().stepSystem, order().stepApps, order().stepSettings];
  const portSpeed = () => (currentLxcCopy() as Record<string, string>).portSpeed;
  const portsLabel = () => currentExtraPortsLabel();
  const appsCopy = () => currentAppsCopy();
  const navigate = useNavigate();
  const [selected, setSelected] = createSignal<PlanCode>((search().plan ?? "t2g") as PlanCode);
  const [distro, setDistro] = createSignal(distributions.find((distribution) => distribution.support === "Recommended")?.name ?? distributions[0].name);
  const [sshKey, setSshKey] = createSignal("");
  const [hostId, setHostId] = createSignal<string | undefined>(undefined);
  const hostList = useHosts();
  const chosenHost = () => hostList()?.find((h) => h.id === hostId());
  const hostName = () => chosenHost()?.name;
  const [billingMonths, setBillingMonths] = createSignal<BillingMonths>(search().months ?? 1);
  const [managed, setManaged] = createSignal(false);
  const [storage, setStorage] = createSignal(0);
  const storageOffered = useStorageAtCheckout();
  const [backups, setBackups] = createSignal(false);
  const backupsOffered = useBackupsAtCheckout();
  const [summaryOpen, setSummaryOpen] = createSignal(false);
  // The order is split in steps: plan, system, apps, then settings. The summary stays beside them.
  const firstStep = search().step === "system" ? 1 : 0;
  const [step, setStep] = createSignal(firstStep);
  // Furthest step reached with Next. Checkout opens only once every step was gone through.
  const [reached, setReached] = createSignal(firstStep);
  let stepsRef: HTMLDivElement | undefined;
  scrollToStep(step, () => stepsRef);
  const [checkoutWarning, setCheckoutWarning] = createSignal(false);
  const goToStep = (index: number) => {
    setStep(index);
    setReached((value) => Math.max(value, index));
    setCheckoutWarning(false);
  };
  const [appSlug, setAppSlug] = createSignal<string | null>(findApp(search().app)?.slug ?? null);
  // Address of the app: the customer's own domain, once its DNS points to the shared IPv4 of the host
  // (POST /api/domains/check). The order API checks again.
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
  const blocks = () => (storageOffered() && !freeMode() ? storage() : 0);
  const withBackups = () => backupsOffered() && !freeMode() && backups();
  const backupPrice = () => `${money(backupMonthlyPrice(plan().price))}/${copy().month}`;
  /** A price of the plan with the storage and the backups chosen. */
  const withExtras = (amount: number, period = 1) =>
    withStorage(amount + (withBackups() ? backupMonthlyPrice(plan().price) * period : 0), blocks(), period);
  const storageText = (count: number) => say("{{size}} GB for {{amount}}/month", { size: count * STORAGE_BLOCK_GB, amount: money(storagePrice(count)) });
  // Arriving to claim without naming an offered plan: select the offered one.
  createEffect(() => {
    const list = grants();
    if (search().free === true && !search().plan && list?.[0]) setSelected(list[0].planCode as PlanCode);
  });

  const plan = () => plans.find((p) => p.code === selected())!;
  const region = "FR";
  const hostname = makeHostname(selected(), hostnameTimestamp);
  const monthlyPrice = () => (freeMode() ? 0 : withExtras(managedMonthlyPrice(plan().price, isManaged())));
  // Discounts are for the plan: the storage and the backups are added after them.
  const fullTotal = () => withExtras(billingTotal(plan().price, months(), isManaged()), months());

  // The promo code of the link: its discount shows from the first step, for the plan and period chosen.
  const [promoAnswer, setPromoAnswer] = createSignal<PromoAnswer & { key?: string }>({});
  const promoKey = () => (search().promo && !freeMode() ? [selected(), months(), isManaged()].join(":") : "");
  createEffect(() => {
    const key = promoKey();
    if (!key) return;
    const request = { plan: selected(), months: months(), managed: isManaged(), code: search().promo! };
    let current = true;
    onCleanup(() => {
      current = false;
    });
    void quotePromo(request).then((answer) => {
      if (current) setPromoAnswer({ ...answer, key });
    });
  });
  // An answer belongs to one plan and period: never show the discount of another one.
  const promo = () => (promoKey() && promoAnswer().key === promoKey() ? (promoAnswer().quote ?? null) : null);
  const promoNote = () => {
    if (!promoKey() || promoAnswer().key !== promoKey()) return undefined;
    if (promo()) return offer().promoHelp;
    return promoAnswer().later ? say("Your code is checked after you sign in.") : promoAnswer().error;
  };
  const total = () => (freeMode() ? 0 : promo() ? withExtras(promo()!.total, months()) : fullTotal());
  const resources = createMemo(() => {
    const { ramMb, diskGb } = PLAN_RESOURCES[plan().code];
    return { ramMb, diskGb: diskGb + blocks() * STORAGE_BLOCK_GB };
  });
  const chosenApp = () => findApp(appSlug());
  const ownDomainBlocked = () => Boolean(chosenApp() && !appDns.verified(appDomain()));
  const chosenAppDomain = () => (chosenApp() && !ownDomainBlocked() ? domainInputKey(appDomain()) : "");

  // A smaller plan or another distribution can make the chosen app unavailable: fall back to None.
  createEffect(() => {
    const slug = appSlug();
    if (slug && !isAppSelectable(slug, resources(), distro())) setAppSlug(null);
  });

  // The address the app's A record must point to, shown in the DNS steps.
  createEffect(() => {
    if (!chosenApp() || hostIp()) return;
    let cancelled = false;
    portalFetch("/api/domains/check")
      .then((response) => (response.ok ? response.json() : null))
      .then((result) => {
        if (!cancelled && typeof result?.expected === "string") setHostIp(result.expected);
      })
      .catch(() => null);
    onCleanup(() => {
      cancelled = true;
    });
  });

  const stepsDone = () => reached() >= ORDER_STEP_COUNT - 1;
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
      ...(search().promo ? { promo: search().promo } : {}),
      ...(chosenAppDomain() ? { appDomain: chosenAppDomain() } : {}),
      ...(blocks() ? { storage: blocks() } : {}),
      ...(withBackups() ? { backups: true } : {}),
    };
    navigate(`/checkout${stringifySearch(checkoutSearch)}`);
  }

  const summaryRows = createMemo(() => {
    const c = copy();
    const apps = appsCopy();
    const app = chosenApp();
    const rows: Array<[string, JSX.Element]> = [
      [c.planLabel, `${plan().name} · ${plan().vcpu} vCPU, ${plan().ram} RAM, ${plan().ssd} SSD`],
      ...(blocks() ? ([[currentMiscCopy().extraStorage, storageText(blocks())]] as Array<[string, JSX.Element]>) : []),
      ...(backupsOffered() && !freeMode() ? ([[say("Backups"), withBackups() ? backupPrice() : say("No backups")]] as Array<[string, JSX.Element]>) : []),
      [stripStep(c.billingPeriod), monthsLabel(c, months())],
      [stripStep(c.management), isManaged() ? `${c.managed} (+20%)` : c.selfManaged],
      [stripStep(c.region), regionLabel(region, chosenHost()?.countryCode, chosenHost()?.continentCode)],
      ...(hostName() ? ([[currentHostsCopy().serverLocation, hostName()]] as Array<[string, JSX.Element]>) : []),
      [stripStep(c.operatingSystem), distro()],
      [stripStep(c.instanceName), <code>{hostname}</code>],
      [apps.summaryApp, app ? `${app.name} (${interpolateApps(apps.byProvider, { provider: app.provider })})` : apps.none],
    ];
    if (app) rows.push([apps.appAddressTitle, chosenAppDomain() || apps.modeOwn]);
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
    <Button data-kh-track="deploy.change_offer" icon={ChevronRight16} onClick={() => goToStep(step() + 1)}>
      {order().next.replace("{{step}}", orderSteps()[step() + 1])}
    </Button>
  );

  return (
    <DashboardShell>
      <PageHeader title={copy().deploy} />
      <div class="kd-split kd-order kd-order--summary-steps">
        <div class="kd-stack" ref={stepsRef}>
          <ProgressIndicator data-kh-track="deploy.go_to_step"
            class="kd-steps"
            steps={orderSteps()}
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
            <ActionableNotification data-kh-track="deploy.notice"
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
              <ActionableNotification data-kh-track="deploy.code"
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
                <TileGroup data-kh-track="deploy.plan"
                  name="instance-plan"
                  legend={stripStep(copy().choosePlan)}
                  class="kd-plan-grid"
                  value={selected()}
                  onChange={(code) => { setSelected(code); planSelect(code); }}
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
                          {order().traffic.replace("{{amount}}", option.traffic)} · {portSpeed()} · {portsLabel()(option.ports)}
                        </span>
                      </>
                    ),
                  }))}
                />
              </Panel>
              <Panel title={stripStep(copy().billingPeriod)}>
                <Select data-kh-track="deploy.period_label"
                  id="billing-period"
                  label={copy().periodLabel}
                  value={String(months())}
                  disabled={freeMode()}
                  onChange={(value) => setBillingMonths(Number(value) as BillingMonths)}
                  helper={freeMode() ? undefined : order().renewHelp}
                  options={billingPeriods.map((period) => ({
                    value: String(period.months),
                    text: `${monthsLabel(copy(), period.months)} · ${money(withExtras(promo() && period.months === months() ? promo()!.total : billingTotal(plan().price, period.months, isManaged()), period.months))}`,
                  }))}
                />
              </Panel>
              <Panel title={stripStep(copy().management)} description={order().managedHelp}>
                <RadioButtonGroup data-kh-track="deploy.set_managed"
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
              <Show when={storageOffered() && !freeMode()}>
                <Panel title={currentMiscCopy().extraStorage}>
                  <Select data-kh-track="deploy.extra_storage"
                    id="extra-storage"
                    label={currentMiscCopy().extraStorage}
                    hideLabel
                    value={String(storage())}
                    onChange={(value) => setStorage(Number(value))}
                    helper={say("Added to the disk of your plan from the start. It renews with the server and cannot be removed later.")}
                    options={Array.from({ length: MAX_STORAGE_BLOCKS + 1 }, (_, count) => ({
                      value: String(count),
                      text: count ? storageText(count) : say("No extra storage"),
                    }))}
                  />
                </Panel>
              </Show>
              <Show when={backupsOffered() && !freeMode()}>
                <Panel
                  title={say("Backups")}
                  description={say("One automatic backup every night, kept for 7 days. {{price}} per month, added to each renewal.", { price: money(backupMonthlyPrice(plan().price)) })}
                >
                  <RadioButtonGroup data-kh-track="deploy.backups"
                    legend={<span class="cds--visually-hidden">{say("Backups")}</span>}
                    name="order-backups"
                    orientation="vertical"
                    value={backups() ? "on" : "off"}
                    onChange={(value) => setBackups(value === "on")}
                    options={[
                      { value: "on", label: `${say("Add backups")} · ${backupPrice()}` },
                      { value: "off", label: say("No backups") },
                    ]}
                  />
                </Panel>
              </Show>
            </Match>

            <Match when={step() === 1}>
              <Panel title={stripStep(copy().operatingSystem)}>
                <OsPicker distro={distro()} onChange={setDistro} ramMb={resources().ramMb} />
              </Panel>
            </Match>

            <Match when={step() === 2}>
              <Panel title={stripStep(appsCopy().sectionTitle)} description={appsCopy().sectionHelp}>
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
                          domain={appDomain()}
                          onDomainChange={setAppDomain}
                          dns={appDns}
                          ip={hostIp()}
                          ownLastStep={appsCopy().ownStep3App}
                        />
                      </div>
                    </div>
                  )}
                </Show>
              </Panel>
            </Match>

            <Match when={step() === 3}>
              <Panel title={currentHostsCopy().serverLocation}>
                <ServerLocation plan={selected()} hostId={hostId()} onChange={setHostId} name="deploy-host" />
              </Panel>
              <Panel title={stripStep(copy().instanceName)} description={order().nameHelp}>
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
                  helper={order().sshHelp}
                />
              </Panel>
            </Match>
          </Switch>

          <div class="kd-steps-nav">
            <Show when={step() > 0} fallback={<span />}>
              <Button data-kh-track="deploy.back" kind="secondary" icon={ChevronLeft16} onClick={() => goToStep(step() - 1)}>
                {copy().back}
              </Button>
            </Show>
            <Show
              when={step() < ORDER_STEP_COUNT - 1}
              fallback={
                <Button data-kh-track="deploy.continue_checkout" icon={ChevronRight16} onClick={openReview} aria-disabled={!checkoutReady() || undefined}>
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
            <Show when={promo()}>
              {(quote) => (
                <dl class="kd-order-lines">
                  <div>
                    <dt>{currentCheckoutCopy().subtotal}</dt>
                    <dd>{money(fullTotal())}</dd>
                  </div>
                  <div>
                    <dt>{offer().discount.replace("{{code}}", quote().code)}</dt>
                    <dd class="kd-positive">-{money(quote().discountAmount)}</dd>
                  </div>
                </dl>
              )}
            </Show>
            <div class="kd-order-total" aria-live="polite">
              <span class="kd-order-total__value">
                {money(total())}
                <Show when={promo()}>
                  {" "}
                  <s class="kd-order-total__before">{money(fullTotal())}</s>
                </Show>
              </span>
              <span class="kd-muted">
                {money(monthlyPrice())}/{copy().month} · {monthsLabel(copy(), months())}
              </span>
              <Show when={promoNote()}>
                <span class="kd-muted">{promoNote()}</span>
              </Show>
            </div>
            {/* Wide screens: the summary stays on screen, so it carries the step buttons. The main
                button keeps its place from step to step; Back sits under it. */}
            <div class="kd-order-actions kd-order-steps">
              <Show
                when={step() < ORDER_STEP_COUNT - 1}
                fallback={
                  <Button data-kh-track="deploy.continue_checkout_2" class={`kd-order-cta${checkoutReady() ? "" : " kd-order-cta--locked"}`} icon={ChevronRight16} onClick={openReview} aria-disabled={!checkoutReady() || undefined}>
                    {copy().continueCheckout}
                  </Button>
                }
              >
                {nextButton()}
              </Show>
              {/* On the first step Back keeps its place, hidden, so the main button does not move. */}
              <Button data-kh-track="deploy.back_2"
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
            <Button data-kh-track="deploy.continue_checkout_3"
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
                title={order().finishTitle}
                subtitle={order().finishBody.replace("{{steps}}", orderSteps().join(", ")).replace("{{step}}", orderSteps()[step()])}
              />
            </Show>
            <Show when={ownDomainBlocked()}>
              <p class="kd-order-blocked" id="deploy-checkout-blocked" role="status">
                <Icon icon={WarningFilled16} />
                {appsCopy().dnsCheckFirst}
              </p>
            </Show>
          </Panel>
        </aside>
      </div>

      <Show when={summaryOpen()}>
        <Modal data-kh-track="deploy.confirm" heading={copy().review} label={copy().confirm} primaryText={copy().continueCheckout} secondaryText={copy().back} onClose={() => setSummaryOpen(false)} onPrimary={proceed} size="sm">
          {summaryList(
            <>
              <div>
                <dt>{stripStep(copy().sshKey)}</dt>
                <dd>{sshKey().trim() ? copy().provided : appsCopy().none}</dd>
              </div>
              <Show when={promo()}>
                {(quote) => (
                  <>
                    <div>
                      <dt>{currentCheckoutCopy().subtotal}</dt>
                      <dd>{money(fullTotal())}</dd>
                    </div>
                    <div>
                      <dt>{offer().discount.replace("{{code}}", quote().code)}</dt>
                      <dd class="kd-positive">-{money(quote().discountAmount)}</dd>
                    </div>
                  </>
                )}
              </Show>
              <div>
                <dt>{currentCheckoutCopy().total}</dt>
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

const ORDER_STEP_COUNT = 4;

function makeHostname(_planCode: string, token: string) {
  return token;
}

function timestampForInstanceName() {
  return crypto.randomUUID().replace(/-/g, "").slice(0, 6);
}
