import { dash } from "@/lib/app-urls";
import { For, Match, Show, Switch, createEffect, createMemo, createSignal } from "solid-js";
import { Button, InlineNotification, Modal, ProgressIndicator, RadioButtonGroup, Select, TextArea, TextInput, TileGroup } from "@/components/ui/carbon";
import { PageHeader, Panel, money } from "@/components/dashboard/ui";
import { OrderConsent } from "@/components/OrderConsent";
import { billingPeriods, billingTotal, type BillingMonths } from "@/data/plans";
import {
  DATABASE_ENGINES,
  DATABASE_HOSTNAME,
  DATABASE_NAME_PATTERN,
  DATABASE_PLANS,
  engineFitsPlan,
  engineVersions,
  findDatabasePlan,
  findEngine,
  type DatabaseEngine,
  type DatabasePlanCode,
} from "@/data/databases";
import { currentOrderCopy } from "@/lxc-order-i18n";
import { fillHosts } from "@/lxc-hosts-i18n";
import { currentProvisionCopy, monthsLabel } from "@/lxc-provision-i18n";
import { scrollToStep } from "@/lib/step-scroll";
import ChevronLeft16 from "@carbon/icons/es/chevron--left/16";
import ChevronRight16 from "@carbon/icons/es/chevron--right/16";
import { portalFetch } from "@/lib/portal-fetch";
import { say } from "@/portal-text";

const steps = () => [say("Engine"), say("Plan"), say("Access"), say("Billing")];

type Billing = {
  fullName: string;
  addressLine1: string;
  city: string;
  postalCode: string;
  country: string;
};

function SummaryList(props: { rows: Array<[string, string]> }) {
  return (
    <dl class="kd-dl kd-dl--compact">
      <For each={props.rows}>
        {([label, value]) => (
          <div>
            <dt>{label}</dt>
            <dd>{value}</dd>
          </div>
        )}
      </For>
    </dl>
  );
}

export default function NewDatabase() {
  const [step, setStep] = createSignal(0);
  const [reached, setReached] = createSignal(0);
  let stepsRef: HTMLDivElement | undefined;
  scrollToStep(step, () => stepsRef);
  const [engine, setEngine] = createSignal<DatabaseEngine>("postgresql");
  const [version, setVersion] = createSignal("");
  const [planCode, setPlanCode] = createSignal<DatabasePlanCode>("db-starter");
  const [months, setMonths] = createSignal<BillingMonths>(1);
  const [name, setName] = createSignal("app");
  const [allowAny, setAllowAny] = createSignal(true);
  const [allowText, setAllowText] = createSignal("");
  const [billing, setBilling] = createSignal<Billing>({ fullName: "", addressLine1: "", city: "", postalCode: "", country: "" });
  const [review, setReview] = createSignal(false);
  const [warning, setWarning] = createSignal<string | null>(null);
  const [submitting, setSubmitting] = createSignal(false);
  const [agreed, setAgreed] = createSignal(false);
  const [error, setError] = createSignal<{ message: string; needsTopup?: boolean } | null>(null);
  const idempotencyKey = crypto.randomUUID();

  portalFetch("/api/profile")
    .then((response) => (response.ok ? response.json() : null))
    .then((payload) => {
      if (!payload) return;
      const profile = payload.billingProfile || {};
      setBilling({
        fullName: profile.fullName || payload.user?.fullName || "",
        addressLine1: profile.addressLine1 || "",
        city: profile.city || "",
        postalCode: profile.postalCode || "",
        country: profile.country || payload.user?.country || "",
      });
    })
    .catch(() => undefined);

  const engineInfo = createMemo(() => findEngine(engine())!);
  const versions = createMemo(() => engineVersions(engineInfo()));
  const engineVersion = () => (versions().includes(version()) ? version() : engineInfo().version);
  const plan = () => findDatabasePlan(planCode())!;
  const total = () => billingTotal(plan().price, months());
  const allowlist = createMemo(() =>
    allowText()
      .split(/[\s,]+/)
      .map((entry) => entry.trim())
      .filter(Boolean),
  );

  // A plan too small for the engine (MongoDB) moves up to the smallest that fits.
  createEffect(() => {
    if (!engineFitsPlan(engineInfo(), planCode())) setPlanCode(engineInfo().minPlan);
  });

  const stepProblem = (index: number): string | null => {
    if (index === 2) {
      if (!DATABASE_NAME_PATTERN.test(name())) return say("The database name needs 3 to 31 lowercase letters, digits or underscores, starting with a letter.");
      if (!allowAny() && allowlist().length === 0) return say("Add at least one IP address, or allow connections from anywhere.");
    }
    if (index === 3) {
      const b = billing();
      if (b.fullName.trim().length < 2 || b.addressLine1.trim().length < 3 || b.city.trim().length < 2 || !b.postalCode.trim() || b.country.trim().length < 2)
        return say("Fill in the billing details: full name, address, city, postal code and country.");
    }
    return null;
  };

  const goTo = (index: number) => {
    setWarning(null);
    setStep(index);
    setReached((value) => Math.max(value, index));
  };

  const next = () => {
    const problem = stepProblem(step());
    if (problem) {
      setWarning(problem);
      return;
    }
    goTo(step() + 1);
  };

  const ready = () => reached() >= steps().length - 1 && !stepProblem(2) && !stepProblem(3);

  const openReview = () => {
    if (reached() < steps().length - 1) {
      setWarning(fillHosts(currentOrderCopy().finishBody, { steps: steps().join(", "), step: steps()[step()] }));
      return;
    }
    const problem = stepProblem(2) || stepProblem(3);
    if (problem) {
      setWarning(problem);
      return;
    }
    setReview(true);
  };

  async function submit() {
    setSubmitting(true);
    setError(null);
    const response = await portalFetch("/api/databases", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        engine: engine(),
        version: engineVersion(),
        plan: planCode(),
        name: name(),
        billingMonths: months(),
        allowAny: allowAny(),
        allowlist: allowlist(),
        idempotencyKey,
        billing: billing(),
      }),
    }).catch(() => null);
    const payload = response ? await response.json().catch(() => ({})) : {};
    setSubmitting(false);
    if (response?.status === 401) {
      window.location.href = "/login";
      return;
    }
    if (!response?.ok) {
      setError({ message: payload.error || say("Unable to create the database"), needsTopup: payload.needsTopup });
      return;
    }
    window.location.href = payload.redirectUrl || "/dashboard/databases";
  }

  const ramLabel = (ramMb: number) => (ramMb >= 1024 ? `${ramMb / 1024} GB` : `${ramMb} MB`);
  const summary = createMemo<Array<[string, string]>>(() => [
    [say("Engine"), `${engineInfo().name} ${engineVersion()}`],
    [say("Plan"), `${plan().name} · ${ramLabel(plan().ramMb)} RAM · ${say("{{size}} GB storage", { size: plan().diskGb })}`],
    [say("Database"), name()],
    [say("Access"), allowAny() ? say("From anywhere (TLS and password)") : say("{{count}} allowed IP addresses", { count: allowlist().length })],
    [say("Period"), monthsLabel(currentProvisionCopy(), months())],
    [say("Endpoint"), `${DATABASE_HOSTNAME}:<port>`],
  ]);

  const billingField = (key: keyof Billing, id: string, label: string) => (
    <TextInput id={id} label={label} value={billing()[key]} onValue={(value) => setBilling({ ...billing(), [key]: value })} />
  );

  return (
    <>
      <PageHeader title={say("Create a database")} lead={say("One container per database, TLS on every connection and daily backups kept 7 days.")} />
      <div class="kd-split kd-order kd-order--summary-steps">
        <div class="kd-stack" ref={stepsRef}>
          <ProgressIndicator class="kd-steps" steps={steps()} current={step()} spaceEqually canSelect={(index) => index <= reached()} onSelect={goTo} />

          <Switch>
            <Match when={step() === 0}>
              <Panel title={say("Engine")}>
                <TileGroup
                  name="db-engine"
                  legend={say("Engine")}
                  class="kd-os-grid kd-db-engines"
                  value={engine()}
                  onChange={setEngine}
                  options={DATABASE_ENGINES.map((option) => ({
                    value: option.slug,
                    class: "kd-os-tile kd-db-tile",
                    content: (
                      <>
                        <img src={option.logo} alt="" width={32} height={32} />
                        <strong>{option.name}</strong>
                        <span class="kd-muted">{say(option.description)}</span>
                        <span class="kd-muted">{say("Version {{version}}", { version: engineVersions(option).join(", ") })}</span>
                      </>
                    ),
                  }))}
                />
                <Show when={versions().length > 1}>
                  <Select
                    id="db-version"
                    label={say("{{name}} version", { name: engineInfo().name })}
                    value={engineVersion()}
                    onChange={setVersion}
                    helper={say("{{name}} is the default. The version stays the same for the life of the database.", { name: `${engineInfo().name} ${versions()[0]}` })}
                    class="kd-db-version"
                    options={versions().map((item, index) => ({
                      value: item,
                      text: `${engineInfo().name} ${item}${index === 0 ? ` (${say("default")})` : index === versions().length - 1 ? ` (${say("latest")})` : ""}`,
                    }))}
                  />
                </Show>
              </Panel>
            </Match>

            <Match when={step() === 1}>
              <Panel title={say("Plan")} description={say("Same plans for every engine. You can move to a bigger plan later.")}>
                <TileGroup
                  name="db-plan"
                  legend={say("Plan")}
                  class="kd-plan-grid"
                  value={planCode()}
                  onChange={setPlanCode}
                  options={DATABASE_PLANS.map((option) => {
                    const fits = engineFitsPlan(engineInfo(), option.code);
                    return {
                      value: option.code,
                      class: "kd-plan-tile",
                      disabled: !fits,
                      content: (
                        <>
                          <strong class="kd-plan-tile__name">{option.name}</strong>
                          <span class="kd-plan-tile__price">
                            {money(option.price)}
                            <span class="kd-muted">/{currentProvisionCopy().month}</span>
                          </span>
                          <span class="kd-muted">
                            {ramLabel(option.ramMb)} RAM · {say("{{size}} GB storage", { size: option.diskGb })} · {option.vcpu} vCPU
                          </span>
                          <span class="kd-muted">{fits ? say("Daily backups, 7 kept") : say("{{name}} needs more memory", { name: engineInfo().name })}</span>
                        </>
                      ),
                    };
                  })}
                />
              </Panel>
              <Panel title={say("Billing period")}>
                <Select
                  id="db-period"
                  label={say("Period")}
                  value={String(months())}
                  onChange={(value) => setMonths(Number(value) as BillingMonths)}
                  helper={say("Renewals are paid from your credit for the same period.")}
                  options={billingPeriods.map((period) => ({ value: String(period.months), text: `${monthsLabel(currentProvisionCopy(), period.months)} · ${money(billingTotal(plan().price, period.months))}` }))}
                />
              </Panel>
            </Match>

            <Match when={step() === 2}>
              <Panel
                title={say("Database name")}
                description={
                  engine() === "sqlite" ? say("Name shown in your list. SQLite connections use a token instead of a user.") : say("Also the user name. Lowercase letters, digits and underscores.")
                }
              >
                <TextInput
                  id="db-name"
                  label={say("Name")}
                  value={name()}
                  maxLength={31}
                  onValue={(value) => setName(value.toLowerCase())}
                  invalid={Boolean(name()) && !DATABASE_NAME_PATTERN.test(name())}
                  invalidText="3 to 31 lowercase letters, digits or underscores, starting with a letter."
                />
              </Panel>
              <Panel title={say("Who can connect")} description={say("Every connection uses TLS and a password. Limit it to your servers' IP addresses for more safety.")}>
                <RadioButtonGroup
                  legend={<span class="cds--visually-hidden">{say("Who can connect")}</span>}
                  name="db-access"
                  orientation="vertical"
                  value={allowAny() ? "any" : "list"}
                  onChange={(value) => setAllowAny(value === "any")}
                  options={[
                    { id: "db-access-any", value: "any", label: say("From anywhere") },
                    { id: "db-access-list", value: "list", label: say("Only from these IP addresses") },
                  ]}
                />
                <Show when={!allowAny()}>
                  <TextArea
                    id="db-allowlist"
                    label={say("IP addresses or ranges")}
                    rows={4}
                    placeholder={"203.0.113.10\n198.51.100.0/24\n2001:db8::/64"}
                    value={allowText()}
                    onValue={setAllowText}
                    helper={say("One per line. IPv4 or IPv6, with an optional /range.")}
                  />
                </Show>
              </Panel>
            </Match>

            <Match when={step() === 3}>
              <Panel title={say("Billing details")} description={say("Printed on the invoice. Saved to your profile for next time.")}>
                <div class="kd-billing-form">
                  {billingField("fullName", "db-bill-name", say("Full name"))}
                  {billingField("addressLine1", "db-bill-address", say("Address"))}
                  {billingField("city", "db-bill-city", say("City"))}
                  {billingField("postalCode", "db-bill-zip", say("Postal code"))}
                  {billingField("country", "db-bill-country", say("Country"))}
                </div>
              </Panel>
            </Match>
          </Switch>

          <Show when={warning()}>
            {(text) => <InlineNotification kind="warning" lowContrast hideCloseButton role="alert" title={say("Not yet.")} subtitle={text()} class="kd-order-warning" />}
          </Show>

          {/* Wide screens: Back and Next are in the pinned summary. Only Cancel stays here, on the
              first step. Narrow screens keep all of these buttons under the form. */}
          <div class={`kd-steps-nav${step() === 0 ? " kd-steps-nav--cancel" : ""}`}>
            <Show
              when={step() > 0}
              fallback={
                <Button kind="ghost" href="/dashboard/databases">
                  {say("Cancel")}
                </Button>
              }
            >
              <Button class="kd-order-checkout" kind="secondary" icon={ChevronLeft16} onClick={() => goTo(step() - 1)}>
                {say("Back")}
              </Button>
            </Show>
            <Show
              when={step() < steps().length - 1}
              fallback={
                <Button class="kd-order-checkout" icon={ChevronRight16} onClick={openReview} aria-disabled={!ready() || undefined}>
                  {say("Review and pay")}
                </Button>
              }
            >
              <Button class="kd-order-checkout" icon={ChevronRight16} onClick={next}>
                {fillHosts(currentOrderCopy().next, { step: steps()[step() + 1] })}
              </Button>
            </Show>
          </div>
        </div>

        <aside class="kd-order-aside">
          <Panel title={say("Summary")}>
            <SummaryList rows={summary()} />
            <div class="kd-order-total">
              <span class="kd-order-total__value">{money(total())}</span>
              <span class="kd-muted">
                {money(plan().price)}/{currentProvisionCopy().month} · {monthsLabel(currentProvisionCopy(), months())}, {say("paid from your credit")}
              </span>
            </div>
            {/* Wide screens: the summary stays on screen, so it carries the step buttons. The main
                button keeps its place from step to step; Back sits under it. */}
            <div class="kd-order-actions kd-order-steps">
              <Show
                when={step() < steps().length - 1}
                fallback={
                  <Button class={`kd-order-cta${ready() ? "" : " kd-order-cta--locked"}`} icon={ChevronRight16} onClick={openReview} aria-disabled={!ready() || undefined}>
                    {say("Review and pay")}
                  </Button>
                }
              >
                <Button icon={ChevronRight16} onClick={next}>
                  {fillHosts(currentOrderCopy().next, { step: steps()[step() + 1] })}
                </Button>
              </Show>
              {/* On the first step Back keeps its place, hidden, so the main button does not move. */}
              <Button
                kind="secondary"
                icon={ChevronLeft16}
                onClick={() => goTo(step() - 1)}
                class={step() === 0 ? "kd-order-steps__back--hidden" : undefined}
                aria-hidden={step() === 0 || undefined}
                tabIndex={step() === 0 ? -1 : undefined}
                disabled={step() === 0}
              >
                {say("Back")}
              </Button>
            </div>
            {/* Narrow screens (steps are under the form): looks disabled until every step is done,
                but stays clickable to explain why. */}
            <Button class={`kd-order-cta kd-order-checkout${ready() ? "" : " kd-order-cta--locked"}`} icon={ChevronRight16} onClick={openReview} aria-disabled={!ready() || undefined}>
              {say("Review and pay")}
            </Button>
          </Panel>
        </aside>
      </div>

      <Show when={review()}>
        <Modal
          heading={say("Confirm your database")}
          primaryText={submitting() ? say("Creating...") : say("Pay {{amount}} from credit", { amount: money(total()) })}
          secondaryText={say("Back")}
          primaryDisabled={submitting() || !agreed()}
          onClose={() => setReview(false)}
          onPrimary={() => void submit()}
        >
          <SummaryList rows={summary()} />
          <p class="kd-muted">{say("The database is ready a few minutes after payment. Its connection details appear on its page.")}</p>
          <OrderConsent id="db-consent" checked={agreed()} onChange={setAgreed} />
          <Show when={error()}>
            {(failure) => (
              <InlineNotification
                kind="error"
                lowContrast
                hideCloseButton
                title={failure().message}
                subtitle={failure().needsTopup ? say("Add credit from your KmerHosting account, then come back.") : undefined}
              />
            )}
          </Show>
          <Show when={error()?.needsTopup}>
            <Button kind="tertiary" size="sm" href={dash("/?view=credit")} target="_blank" rel="noreferrer">
              {say("Add credit")}
            </Button>
          </Show>
        </Modal>
      </Show>
    </>
  );
}
