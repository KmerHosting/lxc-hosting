import { say } from "@/portal-text";
import { dash } from "@/lib/app-urls";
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
import { parseCheckoutSearch, searchObject } from "@/lib/deploy-search";
import { setHead } from "@/lib/head";
import { currentHostsCopy } from "@/lxc-hosts-i18n";
import { useHosts } from "@/lib/hosts";
import Wallet16 from "@carbon/icons/es/wallet/16";
import { portalFetch } from "@/lib/portal-fetch";

type FreeGrant = {
  planCode: string;
  freeMonths: number;
  claimDeadline: string;
  campaignTitle: string;
};
type PromoQuote = { code: string; fullAmount: number; discountAmount: number; total: number };
type Billing = { fullName: string; addressLine1: string; city: string; postalCode: string; country: string };

export default function Checkout() {
  setHead(() => ({ meta: [{ title: `${say("Checkout")} — KmerHosting` }, { name: "robots", content: "noindex" }] }));
  const location = useLocation();
  const navigate = useNavigate();
  // validateSearch: an invalid value throws a 400 that the root error boundary shows.
  const s = createMemo(() => parseCheckoutSearch(searchObject(location.search)));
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
  // A free offer covers the plan as is: its own number of months, self-managed.
  const freeMode = () => Boolean(grant() && useGrant());
  const months = () => (freeMode() ? grant()!.freeMonths : s().months) as BillingMonths;
  const managed = () => (freeMode() ? false : s().managed);
  const monthlyPrice = () => managedMonthlyPrice(plan().price, managed());
  const fullTotal = () => billingTotal(plan().price, months(), managed());
  const total = () => (freeMode() ? 0 : (promo()?.total ?? fullTotal()));

  createEffect(
    on([() => plan().code, () => s().free], ([code, free]) => {
      portalFetch("/api/promo")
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

  async function applyPromo(fromLink = false) {
    const code = promoInput().trim();
    if (!code) return;
    setPromoBusy(true);
    setPromoError("");
    const response = await portalFetch("/api/promo", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ plan: plan().code, billingMonths: s().months, managed: s().managed, promoCode: code }),
    }).catch(() => null);
    const payload = response ? await response.json().catch(() => ({})) : {};
    setPromoBusy(false);
    // Signed out: the code stays in the field, the page asks to sign in when ordering.
    if (fromLink && response?.status === 401) return;
    if (!response?.ok) {
      setPromo(null);
      setPromoError(payload.error || order().codeError);
      return;
    }
    setPromo(payload as PromoQuote);
  }

  // The code of a promo banner link is applied when the page opens.
  onMount(() => {
    const code = s().promo;
    if (!code || s().free) return;
    setPromoInput(code);
    void applyPromo(true);
  });
  const [loading, setLoading] = createSignal(false);
  const [accepted, setAccepted] = createSignal(false);
  const [checkoutError, setCheckoutError] = createSignal<{ message: string; needsTopup?: boolean } | null>(null);
  const [billingName, setBillingName] = createSignal("");
  const [billingAddress, setBillingAddress] = createSignal("");
  const [billingCity, setBillingCity] = createSignal("");
  const [billingZip, setBillingZip] = createSignal("");
  const [billingCountry, setBillingCountry] = createSignal("");
  const idempotencyKey = crypto.randomUUID();

  portalFetch("/api/profile")
    .then((response) => (response.ok ? response.json() : null))
    .then((payload) => {
      if (!payload) return;
      const profile = payload.billingProfile || {};
      setBillingName(profile.fullName || payload.user?.fullName || "");
      setBillingAddress(profile.addressLine1 || "");
      setBillingCity(profile.city || "");
      setBillingZip(profile.postalCode || "");
      setBillingCountry(profile.country || payload.user?.country || "");
    })
    .catch(() => undefined);

  async function submitOrder(savedBilling?: Billing) {
    setLoading(true);
    setCheckoutError(null);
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
        freeGrant: freeNow,
        promoCode: !freeNow && quote ? quote.code : undefined,
        billing: savedBilling || {
          fullName: billingName(),
          addressLine1: billingAddress(),
          city: billingCity(),
          postalCode: billingZip(),
          country: billingCountry(),
        },
      }),
    }).catch(() => null);
    // No answer, even after the automatic retry: say so instead of waiting forever.
    if (!response) {
      setCheckoutError({ message: order().orderError });
      setLoading(false);
      return;
    }
    const payload = await response.json().catch(() => ({}));
    if (response.status === 401) {
      navigate("/login");
      return;
    }
    if (!response.ok) {
      setCheckoutError({
        message: payload.needsTopup
          ? copy().insufficientCreditDirect.replace("{{months}}", String(s().months)).replace("{{plan}}", plan().name)
          : payload.code === "host_full"
            ? currentHostsCopy().fullForPlan
            : payload.code === "host_unavailable"
              ? currentHostsCopy().errHost
              : payload.error || order().orderError,
        needsTopup: Boolean(payload.needsTopup),
      });
      setLoading(false);
      return;
    }
    if (payload.redirectUrl) {
      window.location.href = payload.redirectUrl;
      return;
    }
    navigate("/dashboard/instances");
  }

  const onSubmit: JSX.EventHandler<HTMLFormElement, SubmitEvent> = (event) => {
    event.preventDefault();
    if (accepted()) void submitOrder();
  };

  const payDirectly = () => {
    if (!accepted()) return;
    if (![billingName(), billingAddress(), billingCity(), billingZip(), billingCountry()].every((value) => value.trim())) {
      setCheckoutError({ message: copy().billingRequiredDirect });
      return;
    }
    const billing: Billing = {
      fullName: billingName(),
      addressLine1: billingAddress(),
      city: billingCity(),
      postalCode: billingZip(),
      country: billingCountry(),
    };
    sessionStorage.setItem("kmerhosting.lxc.resume-checkout", JSON.stringify({ billing }));
    const continueUrl = new URL(window.location.href);
    continueUrl.searchParams.set("resume_checkout", "1");
    const dashboardUrl = new URL(dash("/"));
    dashboardUrl.searchParams.set("view", "credit");
    dashboardUrl.searchParams.set("checkout_amount", total().toFixed(2));
    dashboardUrl.searchParams.set("continue_url", continueUrl.toString());
    window.location.assign(dashboardUrl.toString());
  };

  onMount(() => {
    if (!new URLSearchParams(window.location.search).has("resume_checkout")) return;
    const raw = sessionStorage.getItem("kmerhosting.lxc.resume-checkout");
    if (!raw) return;
    try {
      const resume = JSON.parse(raw);
      if (!resume.billing) return;
      // Saved by payDirectly only after the box was ticked for this order.
      setAccepted(true);
      setBillingName(resume.billing.fullName || "");
      setBillingAddress(resume.billing.addressLine1 || "");
      setBillingCity(resume.billing.city || "");
      setBillingZip(resume.billing.postalCode || "");
      setBillingCountry(resume.billing.country || "");
      void submitOrder(resume.billing);
    } catch {
      sessionStorage.removeItem("kmerhosting.lxc.resume-checkout");
    }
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
              <ActionableNotification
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
                        : undefined
                    }
                    onValue={(value) => {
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
                      <Button kind="tertiary" disabled={promoBusy() || !promoInput().trim()} onClick={() => void applyPromo()}>
                        {offer().apply}
                      </Button>
                    }
                  >
                    <Button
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
              <InlineNotification kind="info" lowContrast hideCloseButton title={copy().accountCredit} subtitle={copy().paymentChoiceHelp} />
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
                <dt>{copy().total}</dt>
                <dd>{money(total())}</dd>
              </div>
            </dl>
            <OrderConsent id="checkout-consent" checked={accepted()} onChange={setAccepted} />
            <div class="kd-order-actions">
              <Show
                when={freeMode()}
                fallback={
                  <>
                    <Button disabled={loading() || !accepted()} onClick={payDirectly}>
                      {loading() ? copy().processing : copy().payDirectly.replace("{{amount}}", total().toFixed(2))}
                    </Button>
                    <Button type="submit" kind="tertiary" icon={Wallet16} disabled={loading() || !accepted()}>
                      {loading() ? copy().processing : `${copy().useCreditDeploy} (${total().toFixed(2)} USD)`}
                    </Button>
                  </>
                }
              >
                <Button type="submit" disabled={loading() || !accepted()}>
                  {loading() ? copy().processing : offer().claimFree}
                </Button>
              </Show>
            </div>
          </Panel>
        </aside>
      </form>

      <Show when={checkoutError()}>
        {(error) => (
          <Modal
            heading={copy().paymentCannotContinue}
            primaryText={error().needsTopup ? copy().payDirectly.replace("{{amount}}", total().toFixed(2)) : copy().close}
            secondaryText={error().needsTopup ? copy().close : undefined}
            onClose={() => setCheckoutError(null)}
            onPrimary={() => {
              if (error().needsTopup) payDirectly();
              else setCheckoutError(null);
            }}
            size="sm"
          >
            <p>{error().message}</p>
          </Modal>
        )}
      </Show>
    </DashboardShell>
  );
}

function timestampForInstanceName() {
  return crypto.randomUUID().replace(/-/g, "").slice(0, 6);
}
