import { OrderDue } from "@/components/OrderDue";
import { checkoutError as countRefusal, checkoutStep } from "@/lib/usage";
import { say, sayServer } from "@/portal-text";
import { Show, For, createEffect, createMemo, createSignal, on, onMount, type JSX } from "solid-js";
import { useLocation, useNavigate } from "@solidjs/router";
import { ActionableNotification, Button, InlineNotification, Modal, TextInput } from "@/components/ui/carbon";
import { OrderConsent } from "@/components/OrderConsent";
import { DashboardShell } from "@/components/dashboard/DashboardShell";
import { PageHeader, Panel, money } from "@/components/dashboard/ui";
import { billingTotal, distributions, managedMonthlyPrice, plans, type BillingMonths } from "@/data/plans";
import { currentCheckoutCopy, currentProvisionCopy, monthsLabel } from "@/lxc-provision-i18n";
import { currentOrderCopy, stripStep } from "@/lxc-order-i18n";
import { findApp } from "@/data/apps";
import { interpolateApps, currentAppsCopy } from "@/lxc-apps-i18n";
import { regionLabel } from "@/lib/region";
import { currentOfferCopy } from "@/lib/offer-copy";
import { checkoutPath, parseCheckoutSearch, searchObject, type CheckoutSearch } from "@/lib/deploy-search";
import { setHead } from "@/lib/head";
import { currentHostsCopy } from "@/lxc-hosts-i18n";
import { useBackupsAtCheckout, useHosts } from "@/lib/hosts";
import { backupMonthlyPrice, backupsField } from "@/lib/backup-price";
import { STORAGE_BLOCK_GB, storageField, storagePrice, withStorage } from "@/lib/order-storage";
import { currentMiscCopy } from "@/lxc-misc-i18n";
import { portalFetch } from "@/lib/portal-fetch";
import { quotePromo, type PromoQuote } from "@/lib/promo-quote";
import { createPurchase, readBalance } from "@/lib/purchase";
import { takeDraft, type PurchaseDraft } from "@/lib/purchase-draft";
import { belongsTo, billingComplete, micros, nextStep, type Billing } from "@/lib/purchase-resume";

type FreeGrant = {
  planCode: string;
  freeMonths: number;
  claimDeadline: string;
  campaignTitle: string;
};
/** Everything chosen for the order, kept while the customer signs in or tops up. */
type CheckoutDraft = { search: CheckoutSearch; billing: Billing; promo: string; promoApplied: boolean; useGrant: boolean; consent: boolean };

export default function Checkout() {
  setHead(() => ({ meta: [{ title: `${say("Checkout")} — KmerHosting` }, { name: "robots", content: "noindex" }] }));
  const location = useLocation();
  const navigate = useNavigate();
  const purchase = createPurchase();
  const draft = takeDraft<CheckoutDraft>("vps");
  // Back from signing in or a top-up: the choices come from the draft. They also go back in the
  // address, as when the page was first opened, so a reload keeps them.
  const openedSearch = location.search;
  const [restored, setRestored] = createSignal<CheckoutSearch | null>(null);
  const showSearch = (search: CheckoutSearch) => {
    setRestored(search);
    window.history.replaceState(window.history.state, "", checkoutPath(search));
  };
  if (draft) showSearch(draft.data.search);
  // validateSearch: an invalid value throws a 400 that the root error boundary shows.
  const s = createMemo(() => {
    const kept = restored();
    return kept && location.search === openedSearch ? kept : parseCheckoutSearch(searchObject(location.search));
  });
  const copy = () => currentCheckoutCopy();
  const order = () => currentOrderCopy();
  const offer = () => currentOfferCopy();
  const appsCopy = () => currentAppsCopy();
  const chosenApp = () => findApp(s().app);
  const plan = () => plans.find((p) => p.code === s().plan) ?? plans[2];
  const distribution = () => distributions.find((item) => item.name === s().distro) ?? distributions[0];
  // Random fallback name, drawn once when the link names none.
  const fallbackHostname = timestampForInstanceName();
  const hostname = () => s().hostname || fallbackHostname;
  const [grant, setGrant] = createSignal<FreeGrant | null>(null);
  const [useGrant, setUseGrant] = createSignal(false);
  const [promoInput, setPromoInput] = createSignal("");
  const [promo, setPromo] = createSignal<PromoQuote | null>(null);
  const [promoError, setPromoError] = createSignal("");
  const [promoBusy, setPromoBusy] = createSignal(false);
  // A visitor's code that could not be checked yet: it is checked once signed in.
  const [promoLater, setPromoLater] = createSignal(false);
  // A free offer covers the plan as is: its own number of months, self-managed.
  const freeMode = () => Boolean(grant() && useGrant());
  const months = () => (freeMode() ? grant()!.freeMonths : s().months) as BillingMonths;
  const managed = () => (freeMode() ? false : s().managed);
  const blocks = () => (freeMode() ? 0 : (s().storage ?? 0));
  const backupsOffered = useBackupsAtCheckout();
  const withBackups = () => !freeMode() && s().backups === true;
  const backupPrice = () => `${money(backupMonthlyPrice(plan().price))}/${currentProvisionCopy().month}`;
  /** A price of the plan with the storage and the backups chosen. */
  const withExtras = (amount: number, period = 1) =>
    withStorage(amount + (withBackups() ? backupMonthlyPrice(plan().price) * period : 0), blocks(), period);
  const monthlyPrice = () => withExtras(managedMonthlyPrice(plan().price, managed()));
  // Discounts are for the plan: the storage and the backups are added after them.
  const fullTotal = () => withExtras(billingTotal(plan().price, months(), managed()), months());
  const total = () => (freeMode() ? 0 : promo() ? withExtras(promo()!.total, months()) : fullTotal());

  let grantsReady: Promise<void> = Promise.resolve();
  createEffect(
    on([() => plan().code, () => s().free], ([code, free]) => {
      grantsReady = portalFetch("/api/promo")
        .then((response) => (response.ok ? response.json() : null))
        .then((payload) => {
          const match = (payload?.freeGrants as FreeGrant[] | undefined)?.find((item) => item.planCode === code) || null;
          setGrant(match);
          if (match && free) setUseGrant(true);
        })
        .catch(() => undefined);
    }),
  );

  // A quote belongs to one plan and period: changing them clears it.
  createEffect(
    on([() => plan().code, () => s().months, () => s().managed], () => {
      setPromo(null);
      setPromoError("");
    }),
  );

  async function applyPromo() {
    const code = promoInput().trim();
    if (!code) return;
    setPromoBusy(true);
    setPromoError("");
    setPromoLater(false);
    const answer = await quotePromo({ plan: plan().code, months: s().months, managed: s().managed, code });
    setPromoBusy(false);
    // The code stays in the field, the page asks to sign in when ordering.
    if (answer.later) {
      setPromoLater(true);
      return;
    }
    setPromo(answer.quote ?? null);
    setPromoError(answer.error ?? "");
  }

  // The code of a promo banner link is applied when the page opens.
  onMount(() => {
    const code = s().promo;
    if (draft || !code || s().free) return;
    setPromoInput(code);
    void applyPromo();
  });
  const [loading, setLoading] = createSignal(false);
  const [accepted, setAccepted] = createSignal(false);
  const [checkoutError, setCheckoutError] = createSignal<string | null>(null);
  // The server ordered less than 24 hours ago, when this order would be a second one.
  const [recentOrder, setRecentOrder] = createSignal<{ hostname: string; planName: string } | null>(null);
  // Ordering without backups is asked about once.
  const [backupsAsked, setBackupsAsked] = createSignal(false);
  const [backupsOpen, setBackupsOpen] = createSignal(false);
  const [priceChanged, setPriceChanged] = createSignal(false);
  const [billingName, setBillingName] = createSignal("");
  const [billingAddress, setBillingAddress] = createSignal("");
  const [billingCity, setBillingCity] = createSignal("");
  const [billingZip, setBillingZip] = createSignal("");
  const [billingCountry, setBillingCountry] = createSignal("");
  let idempotencyKey: string = crypto.randomUUID();
  const billing = (): Billing => ({
    fullName: billingName(),
    addressLine1: billingAddress(),
    city: billingCity(),
    postalCode: billingZip(),
    country: billingCountry(),
  });
  // The details typed for this order win over the saved profile.
  let billingRestored = false;

  portalFetch("/api/profile")
    .then((response) => (response.ok ? response.json() : null))
    .then((payload) => {
      if (!payload || billingRestored) return;
      const profile = payload.billingProfile || {};
      setBillingName(profile.fullName || payload.user?.fullName || "");
      setBillingAddress(profile.addressLine1 || "");
      setBillingCity(profile.city || "");
      setBillingZip(profile.postalCode || "");
      setBillingCountry(profile.country || payload.user?.country || "");
    })
    .catch(() => undefined);

  /** The order with every choice on screen, for the pop-ups. */
  const currentOrder = () => {
    const code = promo()?.code ?? promoInput().trim();
    const search: CheckoutSearch = { ...s(), hostname: hostname(), free: s().free || useGrant(), promo: code || undefined };
    const data: CheckoutDraft = { search, billing: billing(), promo: code, promoApplied: Boolean(promo()), useGrant: useGrant(), consent: accepted() };
    return { kind: "vps", data, amountMicros: micros(total()), idempotencyKey, path: checkoutPath(search, true) };
  };

  onMount(() => checkoutStep("open", "started", s().plan));

  async function submitOrder(confirmDuplicate = false) {
    setLoading(true);
    setCheckoutError(null);
    setPriceChanged(false);
    const app = chosenApp();
    const freeNow = freeMode();
    const quote = promo();
    const response = await portalFetch("/api/orders", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        plan: s().plan,
        region: s().region,
        distro: s().distro,
        hostname: hostname(),
        sshKey: s().sshKey,
        hostId: s().hostId,
        billingMonths: months(),
        managed: managed(),
        app: app?.slug,
        appDomain: app && s().appDomain ? s().appDomain : undefined,
        idempotencyKey,
        confirmDuplicate,
        freeGrant: freeNow,
        promoCode: !freeNow && quote ? quote.code : undefined,
        ...storageField(blocks()),
        ...backupsField(withBackups()),
        billing: billing(),
      }),
    }).catch(() => null);
    // No answer, even after the automatic retry: say so instead of waiting forever.
    if (!response) {
      countRefusal("confirm", null, s().plan);
      setCheckoutError(order().orderError);
      setLoading(false);
      return;
    }
    const payload = await response.json().catch(() => ({}));
    if (response.status === 401) {
      checkoutStep("account", "started", s().plan);
      setLoading(false);
      purchase.askSignIn(currentOrder());
      return;
    }
    if (response.status === 409 && payload.code === "recent_order" && payload.recentOrder) {
      setLoading(false);
      setRecentOrder(payload.recentOrder);
      return;
    }
    if (response.status === 409 && payload.code === "backups_unavailable") {
      // The order stays ready, without them.
      setBackupsAsked(true);
      showSearch({ ...s(), backups: undefined });
      setCheckoutError(sayServer(payload.error));
      setLoading(false);
      return;
    }
    if (!response.ok) {
      countRefusal("confirm", payload, s().plan);
      if (!(await purchase.refused(payload, currentOrder()))) {
        setCheckoutError(
          payload.code === "host_full"
            ? blocks()
              ? say("There is no room for this server with this much extra storage. Choose less extra storage, or none.")
              : currentHostsCopy().fullForPlan
            : payload.code === "host_unavailable" ? currentHostsCopy().errHost : payload.error || order().orderError,
        );
      }
      setLoading(false);
      return;
    }
    // Paid from the balance: the address of the answer is only the next page.
    checkoutStep("done", "ok", s().plan);
    if (payload.redirectUrl) {
      window.location.href = payload.redirectUrl;
      return;
    }
    navigate("/dashboard/instances");
  }

  const onSubmit: JSX.EventHandler<HTMLFormElement, SubmitEvent> = (event) => {
    event.preventDefault();
    if (!accepted() || loading()) return;
    if (!billingComplete(billing())) {
      setCheckoutError(say("Fill in the billing details: full name, address, city, postal code and country."));
      return;
    }
    if (backupsOffered() && !freeMode() && !withBackups() && !backupsAsked()) {
      setBackupsOpen(true);
      return;
    }
    placeOrder();
  };

  const placeOrder = () => {
    // Known to be signed out: the same pop-up without sending the order first.
    if (purchase.account() === null) {
      checkoutStep("account", "started", s().plan);
      purchase.askSignIn(currentOrder());
    } else void submitOrder();
  };

  /** Fills the page in again, then finishes the order, or says why it waits for a click. */
  async function resume(saved: PurchaseDraft<CheckoutDraft>) {
    const { data } = saved;
    setLoading(true);
    if (!belongsTo(saved, saved.accountId ? await purchase.ready : null)) {
      showSearch({ ...data.search, sshKey: "", hostname: "", promo: undefined });
      setLoading(false);
      return;
    }
    billingRestored = true;
    setBillingName(data.billing.fullName);
    setBillingAddress(data.billing.addressLine1);
    setBillingCity(data.billing.city);
    setBillingZip(data.billing.postalCode);
    setBillingCountry(data.billing.country);
    setAccepted(data.consent === true);
    setPromoInput(data.promo);
    idempotencyKey = saved.idempotencyKey;
    const accountId = await purchase.ready;
    await grantsReady;
    if (data.useGrant) setUseGrant(true);
    // The price is worked out again before any order: the code may have expired or been used.
    if (data.promo && !freeMode() && (data.promoApplied || saved.resume === "signin")) await applyPromo();
    const balanceMicros = saved.resume === "signin" && accountId ? await readBalance() : null;
    setLoading(false);
    const step = nextStep(saved, { accountId, amountMicros: micros(total()), consent: accepted(), balanceMicros });
    if (step === "finish") await submitOrder();
    else if (step === "changed") {
      setPriceChanged(true);
      // The notice is beside the pay button, below the form on a phone.
      document.getElementById("checkout-consent")?.scrollIntoView({ block: "center" });
    } else if (step === "topup") purchase.askTopUp(currentOrder(), { amountMicros: micros(total()), balanceMicros: balanceMicros ?? 0 });
  }
  onMount(() => {
    if (draft) void resume(draft);
  });

  const hostList = useHosts();
  const chosenHost = () => hostList()?.find((h) => h.id === s().hostId);
  const hostName = () => chosenHost()?.name;
  const orderRows = createMemo(() => {
    const p = plan();
    const d = distribution();
    const app = chosenApp();
    const apps = appsCopy();
    const c = currentProvisionCopy();
    const rows: Array<[string, JSX.Element]> = [
      [c.planLabel, `${p.name} · ${p.vcpu} vCPU, ${p.ram} RAM, ${p.ssd} SSD`],
      ...(blocks()
        ? ([[currentMiscCopy().extraStorage, say("{{size}} GB for {{amount}}/month", { size: blocks() * STORAGE_BLOCK_GB, amount: money(storagePrice(blocks())) })]] as Array<[string, JSX.Element]>)
        : []),
      ...(withBackups() || (backupsOffered() && !freeMode()) ? ([[say("Backups"), withBackups() ? backupPrice() : say("No backups")]] as Array<[string, JSX.Element]>) : []),
      [stripStep(c.region), regionLabel(s().region, chosenHost()?.countryCode, chosenHost()?.continentCode)],
      ...(hostName() ? ([[currentHostsCopy().serverLocation, hostName()]] as Array<[string, JSX.Element]>) : []),
      [stripStep(c.billingPeriod), monthsLabel(c, months())],
      [stripStep(c.management), managed() ? `${c.managed} (+20%)` : c.selfManaged],
      [stripStep(c.operatingSystem), `${d.name} (${d.release})`],
      [stripStep(c.instanceName), <code>{hostname()}</code>],
      [apps.summaryApp, app ? `${app.name} (${interpolateApps(apps.byProvider, { provider: app.provider })})` : apps.none],
    ];
    if (app && s().appDomain) rows.push([apps.appAddressTitle, s().appDomain!]);
    return rows;
  });

  const field = (id: string, label: string, value: () => string, set: (value: string) => void, autoComplete: string) => (
    <TextInput id={id} label={label} required value={value()} autocomplete={autoComplete} onValue={set} />
  );

  return (
    <DashboardShell>
      <PageHeader title={copy().checkout} />
      <form onSubmit={onSubmit} class="kd-split kd-order">
        <div class="kd-stack">
          <Panel title={copy().billingAddress}>
            <div class="kd-billing-form">
              {field("fullname", copy().fullName, billingName, setBillingName, "name")}
              {field("address", copy().address, billingAddress, setBillingAddress, "address-line1")}
              {field("city", copy().city, billingCity, setBillingCity, "address-level2")}
              {field("zip", order().postalCode, billingZip, setBillingZip, "postal-code")}
              {field("country", copy().country, billingCountry, setBillingCountry, "country-name")}
            </div>
          </Panel>

          <Panel title={copy().payment}>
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
              <ActionableNotification data-kh-track="checkout.notice"
                kind="success"
                lowContrast
                inline
                hideCloseButton
                title={offer().freeOfferAvailable.replace("{{plan}}", plan().name).replace("{{months}}", String(grant()!.freeMonths))}
                actionLabel={offer().useFreeOffer}
                onAction={() => setUseGrant(true)}
              />
            </Show>
            <Show when={!freeMode()}>
              <div class="kd-promo">
                {/* Label outside the row, so the field and the button share one top line. */}
                <label for="promo-code" class="cds--label">
                  {offer().promoCode}
                </label>
                <div class="kd-promo-row">
                  <TextInput
                    id="promo-code"
                    label={offer().promoCode}
                    hideLabel
                    value={promo()?.code ?? promoInput()}
                    disabled={Boolean(promo()) || promoBusy()}
                    autocomplete="off"
                    invalid={Boolean(promoError())}
                    invalidText={promoError()}
                    helper={
                      promo()
                        ? `${offer().promoApplied.replace("{{code}}", promo()!.code).replace("{{amount}}", promo()!.discountAmount.toFixed(2))} ${offer().promoHelp}`
                        : promoLater()
                          ? say("Your code is checked after you sign in.")
                          : undefined
                    }
                    onValue={(value) => {
                      setPromoLater(false);
                      setPromoInput(value.toUpperCase());
                      setPromoError("");
                    }}
                    onKeyDown={(event: KeyboardEvent) => {
                      if (event.key === "Enter") {
                        event.preventDefault();
                        void applyPromo();
                      }
                    }}
                  />
                  <Show
                    when={promo()}
                    fallback={
                      <Button data-kh-track="checkout.apply_promo" kind="tertiary" disabled={promoBusy() || !promoInput().trim()} onClick={() => void applyPromo()}>
                        {offer().apply}
                      </Button>
                    }
                  >
                    <Button data-kh-track="checkout.remove_promo"
                      kind="tertiary"
                      onClick={() => {
                        setPromo(null);
                        setPromoInput("");
                      }}
                    >
                      {offer().remove}
                    </Button>
                  </Show>
                </div>
              </div>
            </Show>
          </Panel>
        </div>

        <aside class="kd-order-aside">
          <Panel title={copy().yourOrder}>
            <dl class="kd-dl kd-dl--compact">
              <For each={orderRows()}>
                {([label, value]) => (
                  <div>
                    <dt>{label}</dt>
                    <dd>{value}</dd>
                  </div>
                )}
              </For>
            </dl>
            <dl class="kd-order-lines">
              <div>
                <dt>{copy().monthlyPrice}</dt>
                <dd>{money(monthlyPrice())}</dd>
              </div>
              <div>
                <dt>{copy().subtotal}</dt>
                <dd>{money(fullTotal())}</dd>
              </div>
              <Show when={promo() && !freeMode()}>
                <div>
                  <dt>{offer().discount.replace("{{code}}", promo()!.code)}</dt>
                  <dd class="kd-positive">-{money(promo()!.discountAmount)}</dd>
                </div>
              </Show>
              <Show when={freeMode()}>
                <div>
                  <dt>{offer().free}</dt>
                  <dd class="kd-positive">-{money(fullTotal())}</dd>
                </div>
              </Show>
              <div>
                <dt>{copy().tax}</dt>
                <dd>$0.00</dd>
              </div>
              <div class="kd-order-lines__total">
                <dt>{say("Due now")}</dt>
                <dd>{money(total())}</dd>
              </div>
            </dl>
            <OrderDue account={purchase.account()} dueMicros={micros(total())} renewalMicros={micros(fullTotal())} months={months()} />
            <OrderConsent id="checkout-consent" checked={accepted()} onChange={setAccepted} />
            <Show when={priceChanged()}>
              <InlineNotification kind="warning" lowContrast hideCloseButton role="alert" title={say("The price has changed. Check the new amount before paying.")} />
            </Show>
            <div class="kd-order-actions">
              <Button data-kh-track="checkout.pay_balance" type="submit" disabled={loading() || !accepted()}>
                {loading() ? copy().processing : freeMode() ? offer().claimFree : say("Pay {{amount}} from balance", { amount: money(total()) })}
              </Button>
            </div>
          </Panel>
        </aside>
      </form>

      <Show when={checkoutError()}>
        {(message) => (
          <Modal data-kh-track="checkout.payment_cannot_continue" heading={copy().paymentCannotContinue} primaryText={copy().close} onClose={() => setCheckoutError(null)} onPrimary={() => setCheckoutError(null)} size="sm">
            <p>{message()}</p>
          </Modal>
        )}
      </Show>
      <Show when={backupsOpen()}>
        <Modal data-kh-track="checkout.order_without_backups"
          heading={say("Order without backups?")}
          size="sm"
          primaryText={say("Add backups")}
          secondaryText={say("Continue without backups")}
          onPrimary={() => {
            // The new amount shows on the page, and the customer pays it with one more click.
            setBackupsOpen(false);
            showSearch({ ...s(), backups: true });
          }}
          onSecondary={() => {
            setBackupsOpen(false);
            setBackupsAsked(true);
            placeOrder();
          }}
          onClose={() => setBackupsOpen(false)}
        >
          <p>{say("This order has no backups. With backups, you can restore your server after a mistake or a failed update.")}</p>
          <p>{say("One automatic backup every night, kept for 7 days. {{price}} per month, added to each renewal.", { price: money(backupMonthlyPrice(plan().price)) })}</p>
        </Modal>
      </Show>
      <Show when={recentOrder()}>
        {(recent) => (
          <Modal data-kh-track="checkout.you_already_ordered_server"
            heading={say("You already ordered a server")}
            size="xs"
            primaryText={say("See my servers")}
            secondaryText={say("Order another one")}
            onPrimary={() => navigate("/dashboard/instances")}
            onSecondary={() => {
              setRecentOrder(null);
              void submitOrder(true);
            }}
            onClose={() => setRecentOrder(null)}
          >
            <p>{say("You ordered {{plan}} ({{name}}) in the last 24 hours. A new server can take a few minutes to be ready.", { plan: recent().planName, name: recent().hostname })}</p>
            <p>{say("If you order another one, it is a separate server and you pay {{amount}} now.", { amount: money(total()) })}</p>
          </Modal>
        )}
      </Show>
      <purchase.Popups />
    </DashboardShell>
  );
}

function timestampForInstanceName() {
  return crypto.randomUUID().replace(/-/g, "").slice(0, 6);
}
