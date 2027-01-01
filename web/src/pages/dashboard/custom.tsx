import { OrderDue } from "@/components/OrderDue";
import { For, Show, createSignal } from "solid-js";
import { useParams } from "@solidjs/router";
import { Button, Checkbox, InlineNotification, Select, TextArea, TextInput } from "@/components/ui/carbon";
import { PageHeader, Panel } from "@/components/dashboard/ui";
import { CUSTOM_PLAN_PORTS } from "@/data/custom-plans";
import { billingPeriods, billingTotal, distributions, withCodename, type BillingMonths } from "@/data/plans";
import { OsHeavyNotice } from "@/components/OsHeavyNotice";
import { OrderConsent } from "@/components/OrderConsent";
import { ServerLocation } from "@/components/ServerLocation";
import { currentHostsCopy } from "@/lxc-hosts-i18n";
import ChevronRight16 from "@carbon/icons/es/chevron--right/16";
import { portalFetch } from "@/lib/portal-fetch";
import { signInUrl } from "@/components/BalanceDialog";
import { createPurchase, here } from "@/lib/purchase";
import { takeDraft, type PurchaseDraft } from "@/lib/purchase-draft";
import { belongsTo, billingComplete, micros, nextStep } from "@/lib/purchase-resume";
import { say } from "@/portal-text";
import { currentProvisionCopy, monthsLabel } from "@/lxc-provision-i18n";

// Order page of a custom plan, opened from say("Custom plan") in the KmerHosting dashboard.
// The order goes through POST /api/orders with the offer's plan code and is paid from the balance.
type Offer = {
  code: string;
  name: string;
  price: number;
  vcpu: number;
  ramMb: number;
  diskGb: number;
  trafficTb: number;
  snapshots: number;
  features: string[];
  ordered: boolean;
};

const BILLING_FIELDS = [
  ["fullName", "Full name"],
  ["addressLine1", "Address"],
  ["city", "City"],
  ["postalCode", "Postal code"],
  ["country", "Country"],
] as const;
type Billing = Record<(typeof BILLING_FIELDS)[number][0] | "addressLine2", string>;
const emptyBilling: Billing = { fullName: "", addressLine1: "", addressLine2: "", city: "", postalCode: "", country: "" };

/** Everything chosen for the server, kept while the customer tops up. */
type CustomDraft = {
  offerId: string;
  hostname: string;
  billing: Billing;
  hostId?: string;
  distro: string;
  months: BillingMonths;
  sshKey: string;
  rules: boolean;
  consent: boolean;
};

export default function CustomPlanOrder() {
  const params = useParams();
  const purchase = createPurchase();
  let idempotencyKey: string = crypto.randomUUID();
  let hostname = `vps-${crypto.randomUUID().replace(/-/g, "").slice(0, 6)}`;
  const [offer, setOffer] = createSignal<Offer | null>(null);
  const [missing, setMissing] = createSignal(false);
  const [billing, setBilling] = createSignal<Billing>(emptyBilling);
  const [hostId, setHostId] = createSignal<string | undefined>(undefined);
  const [distro, setDistro] = createSignal(distributions.find((item) => item.name === "Ubuntu 24.04 LTS")?.name || distributions[0]?.name || "");
  const [months, setMonths] = createSignal<BillingMonths>(1);
  const [sshKey, setSshKey] = createSignal("");
  const [accepted, setAccepted] = createSignal(false);
  const [submitting, setSubmitting] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  const [priceChanged, setPriceChanged] = createSignal(false);
  // The details typed for this order win over the saved profile.
  let billingRestored = false;

  portalFetch(`/api/custom-offers/${encodeURIComponent(params.id ?? "")}`)
    .then(async (response) => {
      // The offer belongs to one account: sign in first, then back here (with the draft, not read yet).
      if (response.status === 401) {
        window.location.href = signInUrl(here());
        return;
      }
      if (!response.ok) return setMissing(true);
      setOffer(((await response.json()) as { offer: Offer }).offer);
      const draft = takeDraft<CustomDraft>("custom");
      if (draft) void resume(draft);
    })
    .catch(() => setMissing(true));
  portalFetch("/api/profile")
    .then((response) => (response.ok ? response.json() : {}))
    .then((payload: { billingProfile?: Partial<Billing> | null }) => {
      const saved = payload.billingProfile;
      if (saved && !billingRestored)
        setBilling((current) => Object.fromEntries(Object.entries(current).map(([key, value]) => [key, saved[key as keyof Billing] || value])) as Billing);
    })
    .catch(() => undefined);

  const [agreed, setAgreed] = createSignal(false);
  const total = () => billingTotal(offer()?.price ?? 0, months());

  /** The order with every choice on screen, for the pop-ups. */
  const currentOrder = () => {
    const data: CustomDraft = {
      offerId: params.id ?? "",
      hostname,
      billing: billing(),
      hostId: hostId(),
      distro: distro(),
      months: months(),
      sshKey: sshKey(),
      rules: accepted(),
      consent: agreed(),
    };
    return { kind: "custom", data, amountMicros: micros(total()), idempotencyKey, path: `/dashboard/custom/${encodeURIComponent(params.id ?? "")}` };
  };

  /** Fills the page in again, then finishes the order, or says why it waits for a click. */
  async function resume(saved: PurchaseDraft<CustomDraft>) {
    const { data } = saved;
    const accountId = await purchase.ready;
    if (data.offerId !== params.id || offer()?.ordered || !belongsTo(saved, accountId)) return;
    billingRestored = true;
    hostname = data.hostname;
    idempotencyKey = saved.idempotencyKey;
    setBilling(data.billing);
    setHostId(data.hostId);
    setDistro(data.distro);
    setMonths(data.months);
    setSshKey(data.sshKey);
    setAccepted(data.rules === true);
    setAgreed(data.consent === true);
    const step = nextStep(saved, { accountId, amountMicros: micros(total()), consent: accepted() && agreed() });
    if (step === "finish") await order();
    else if (step === "changed") {
      setPriceChanged(true);
      // The notice is beside the pay button, below the form on a phone.
      document.getElementById("custom-consent")?.scrollIntoView({ block: "center" });
    }
  }

  async function order() {
    const current = offer();
    if (!current) return;
    setSubmitting(true);
    setError(null);
    setPriceChanged(false);
    const response = await portalFetch("/api/orders", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        plan: current.code,
        region: "FR",
        distro: distro(),
        hostname,
        sshKey: sshKey().trim() || undefined,
        hostId: hostId(),
        billingMonths: months(),
        managed: false,
        idempotencyKey,
        billing: billing(),
      }),
    }).catch(() => null);
    const payload = response ? await response.json().catch(() => ({})) : {};
    if (response?.status === 401) {
      // Session expired: back here with everything filled in.
      window.location.href = signInUrl(purchase.keep(currentOrder(), "signin").path);
      return;
    }
    if (!response?.ok) {
      const hostText = payload.code === "host_full" ? currentHostsCopy().fullForPlan : payload.code === "host_unavailable" ? currentHostsCopy().errHost : null;
      if (!(await purchase.refused(payload, currentOrder()))) setError(hostText || payload.error || say("The server could not be ordered. Try again in a moment."));
      setSubmitting(false);
      return;
    }
    window.location.href = payload.redirectUrl || "/dashboard/instances";
  }

  return (
    <Show
      when={!missing()}
      fallback={
        <InlineNotification
          kind="warning"
          lowContrast
          hideCloseButton
          title={say("This offer is not available")}
          subtitle={say("It may have been withdrawn or expired. Contact KmerHosting support for a new one.")}
        />
      }
    >
      <Show when={offer()} fallback={<p class="kd-muted">{say("Loading your offer...")}</p>}>
        {(current) => {
          return (
            <>
              <PageHeader title={current().name} lead={say("A server built for your account.")} />
              <div class="kd-split kd-free-vps">
                <div class="kd-stack">
                  <Show
                    when={!current().ordered}
                    fallback={
                      <>
                        <InlineNotification kind="info" lowContrast hideCloseButton title={say("You already ordered this plan")} />
                        <div>
                          <Button data-kh-track="custom_plan_order.open_servers" href="/dashboard/instances" icon={ChevronRight16}>
                            {say("Open my servers")}
                          </Button>
                        </div>
                      </>
                    }
                  >
                    <Panel title={say("Your server")}>
                      <div class="kd-stack">
                        <Select data-kh-track="custom_plan_order.operating_system"
                          id="custom-distro"
                          label={say("Operating system")}
                          value={distro()}
                          onChange={setDistro}
                          options={distributions.map((item) => ({ value: item.name, text: withCodename(item.name) }))}
                        />
                        <OsHeavyNotice distro={distro()} ramMb={current().ramMb} />
                        <Select data-kh-track="custom_plan_order.billing_period"
                          id="custom-period"
                          label={say("Billing period")}
                          value={String(months())}
                          onChange={(value) => setMonths(Number(value) as BillingMonths)}
                          helper={say("Automatic renewals use this period. You can change it before the next renewal.")}
                          options={billingPeriods.map((period) => ({
                            value: String(period.months),
                            text: `${monthsLabel(currentProvisionCopy(), period.months)} - $${billingTotal(current().price, period.months).toFixed(2)}`,
                          }))}
                        />
                        <TextArea id="custom-ssh" label={say("SSH public key (optional)")} rows={3} value={sshKey()} onValue={setSshKey} />
                      </div>
                    </Panel>
                    <Panel title={currentHostsCopy().serverLocation}>
                      <ServerLocation plan={current().code} hostId={hostId()} onChange={setHostId} name="custom-host" />
                    </Panel>
                    <Panel title={say("Billing details")}>
                      <div class="kd-stack">
                        <For each={BILLING_FIELDS}>
                          {([key, label]) => (
                            <TextInput id={`custom-${key}`} label={say(label)} value={billing()[key]} onValue={(value) => setBilling((prev) => ({ ...prev, [key]: value }))} />
                          )}
                        </For>
                        <Checkbox data-kh-track="custom_plan_order.i_will_not_use"
                          id="custom-rules"
                          label={say("I will not use this server for mining, spam, attacks, phishing or anything illegal. Abuse ends the server without notice.")}
                          checked={accepted()}
                          onChange={setAccepted}
                        />
                        <OrderConsent id="custom-consent" checked={agreed()} onChange={setAgreed} />
                        <Show when={priceChanged()}>
                          <InlineNotification kind="warning" lowContrast hideCloseButton role="alert" title={say("The price has changed. Check the new amount before paying.")} />
                        </Show>
                        <Show when={error()}>{(message) => <InlineNotification kind="error" lowContrast hideCloseButton title={message()} />}</Show>
                        <OrderDue account={purchase.account()} dueMicros={micros(total())} renewalMicros={micros(total())} months={months()} />
                        <div>
                          <Button data-kh-track="custom_plan_order.pay_balance" icon={ChevronRight16} disabled={submitting() || !accepted() || !agreed() || !billingComplete(billing())} onClick={() => void order()}>
                            {submitting() ? say("Ordering...") : say("Pay {{amount}} from balance", { amount: `$${total().toFixed(2)}` })}
                          </Button>
                        </div>
                      </div>
                    </Panel>
                  </Show>
                </div>
                <aside class="kd-stack">
                  <Panel title={say("What you get")}>
                    <ul class="kd-free-vps__list">
                      <li>{say("{{price}}/month", { price: `$${current().price.toFixed(2)}` })}</li>
                      <li>{current().vcpu} vCPU</li>
                      <li>{Number((current().ramMb / 1024).toFixed(2))} GB RAM</li>
                      <li>{say("{{size}} GB NVMe storage", { size: current().diskGb })}</li>
                      <li>{say("{{size}} TB traffic per month", { size: current().trafficTb })}</li>
                      <li>{say("{{count}} extra ports, TCP and UDP", { count: CUSTOM_PLAN_PORTS })}</li>
                      <li>{say("{{count}} snapshots", { count: current().snapshots })}</li>
                      <For each={current().features}>{(feature) => <li>{feature}</li>}</For>
                    </ul>
                  </Panel>
                </aside>
              </div>
              <purchase.Popups />
            </>
          );
        }}
      </Show>
    </Show>
  );
}
