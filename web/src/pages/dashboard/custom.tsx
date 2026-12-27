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
import { say } from "@/portal-text";
import { currentProvisionCopy, monthsLabel } from "@/lxc-provision-i18n";

// Order page of a custom plan, opened from say("Custom plan") in the KmerHosting dashboard.
// The order goes through POST /api/orders with the offer's plan code and is paid from account credit.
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

export default function CustomPlanOrder() {
  const params = useParams();
  const idempotencyKey = crypto.randomUUID();
  const hostname = `vps-${crypto.randomUUID().replace(/-/g, "").slice(0, 6)}`;
  const [offer, setOffer] = createSignal<Offer | null>(null);
  const [missing, setMissing] = createSignal(false);
  const [billing, setBilling] = createSignal<Billing>(emptyBilling);
  const [hostId, setHostId] = createSignal<string | undefined>(undefined);
  const [distro, setDistro] = createSignal(distributions.find((item) => item.name === "Ubuntu 24.04 LTS")?.name || distributions[0]?.name || "");
  const [months, setMonths] = createSignal<BillingMonths>(1);
  const [sshKey, setSshKey] = createSignal("");
  const [accepted, setAccepted] = createSignal(false);
  const [submitting, setSubmitting] = createSignal(false);
  const [error, setError] = createSignal<{ text: string; needsTopup?: boolean } | null>(null);

  portalFetch(`/api/custom-offers/${encodeURIComponent(params.id ?? "")}`)
    .then(async (response) => {
      if (response.status === 401) window.location.href = "/login";
      if (!response.ok) return setMissing(true);
      setOffer(((await response.json()) as { offer: Offer }).offer);
    })
    .catch(() => setMissing(true));
  portalFetch("/api/profile")
    .then((response) => (response.ok ? response.json() : {}))
    .then((payload: { billingProfile?: Partial<Billing> | null }) => {
      const saved = payload.billingProfile;
      if (saved)
        setBilling((current) => Object.fromEntries(Object.entries(current).map(([key, value]) => [key, saved[key as keyof Billing] || value])) as Billing);
    })
    .catch(() => undefined);

  const billingComplete = () => BILLING_FIELDS.every(([key]) => billing()[key].trim().length >= (key === "postalCode" ? 1 : 2));

  const [agreed, setAgreed] = createSignal(false);
  async function order() {
    const current = offer();
    if (!current) return;
    setSubmitting(true);
    setError(null);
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
      window.location.href = "/login";
      return;
    }
    if (!response?.ok) {
      const hostText = payload.code === "host_full" ? currentHostsCopy().fullForPlan : payload.code === "host_unavailable" ? currentHostsCopy().errHost : null;
      setError({ text: hostText || payload.error || say("The server could not be ordered. Try again in a moment."), needsTopup: Boolean(payload.needsTopup) });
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
          const total = () => billingTotal(current().price, months());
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
                          <Button href="/dashboard/instances" icon={ChevronRight16}>
                            {say("Open my servers")}
                          </Button>
                        </div>
                      </>
                    }
                  >
                    <Panel title={say("Your server")}>
                      <div class="kd-stack">
                        <Select
                          id="custom-distro"
                          label={say("Operating system")}
                          value={distro()}
                          onChange={setDistro}
                          options={distributions.map((item) => ({ value: item.name, text: withCodename(item.name) }))}
                        />
                        <OsHeavyNotice distro={distro()} ramMb={current().ramMb} />
                        <Select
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
                        <Checkbox
                          id="custom-rules"
                          label={say("I will not use this server for mining, spam, attacks, phishing or anything illegal. Abuse ends the server without notice.")}
                          checked={accepted()}
                          onChange={setAccepted}
                        />
                        <OrderConsent id="custom-consent" checked={agreed()} onChange={setAgreed} />
                        <Show when={error()}>
                          {(failure) => (
                            <InlineNotification
                              kind="error"
                              lowContrast
                              hideCloseButton
                              title={failure().text}
                              subtitle={failure().needsTopup ? say("Add credit on dash.kmerhosting.com, then order again.") : ""}
                            />
                          )}
                        </Show>
                        <div>
                          <Button icon={ChevronRight16} disabled={submitting() || !accepted() || !agreed() || !billingComplete()} onClick={() => void order()}>
                            {submitting() ? say("Ordering...") : say("Pay {{amount}} from credit", { amount: `$${total().toFixed(2)}` })}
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
            </>
          );
        }}
      </Show>
    </Show>
  );
}
