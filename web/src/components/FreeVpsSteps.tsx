import { For, Match, Show, Switch, createEffect, createSignal, on, onCleanup, type JSX } from "solid-js";
import { Panel, money } from "@/components/dashboard/ui";
import { Button, Checkbox, InlineNotification, ProgressIndicator, TextArea } from "@/components/ui/carbon";
import { Icon } from "@/components/ui/icon";
import { AppCatalogPicker, AppChoiceDetails, isAppSelectable } from "@/components/apps/AppCatalogPicker";
import { DomainChoice, dnsCheck, domainInputKey } from "@/components/apps/DomainChoice";
import { OsPicker } from "@/components/OsPicker";
import { ServerLocation } from "@/components/ServerLocation";
import { appFit, findApp, FREE_VPS_RESOURCES } from "@/data/apps";
import { distributions, FREE_VPS } from "@/data/plans";
import { FREE_VPS_PROBLEMS, FREE_VPS_STEPS, freeVpsProblem, validSshKey } from "@/lib/free-vps-form";
import { useHosts } from "@/lib/hosts";
import { portalFetch } from "@/lib/portal-fetch";
import { placeLabel } from "@/lib/region";
import { scrollToStep } from "@/lib/step-scroll";
import { FREE_VPS_SIGN_IN_URL } from "@/lib/waitlist-intent";
import { currentAppsCopy } from "@/lxc-apps-i18n";
import { currentFreeVpsCopy } from "@/lxc-free-vps-i18n";
import { currentHostsCopy } from "@/lxc-hosts-i18n";
import { currentMiscCopy } from "@/lxc-misc-i18n";
import { currentOrderCopy, stripStep } from "@/lxc-order-i18n";
import { currentProvisionCopy } from "@/lxc-provision-i18n";
import ChevronLeft16 from "@carbon/icons/es/chevron--left/16";
import ChevronRight16 from "@carbon/icons/es/chevron--right/16";
import WarningFilled16 from "@carbon/icons/es/warning--filled/16";

type Problem = ReturnType<typeof freeVpsProblem>;

const shortName = () => `free-${crypto.randomUUID().replace(/-/g, "").slice(0, 6)}`;

/**
 * The request of an invited customer, in the steps of the paid order: server, system, app, SSH key,
 * then review and send. Every choice is kept here, so going back loses nothing.
 */
export function FreeVpsSteps(props: { onSent: () => Promise<unknown>; onInvitationEnded: (problem: Problem) => void }) {
  const free = () => currentFreeVpsCopy();
  const copy = () => currentProvisionCopy();
  const order = () => currentOrderCopy();
  const appsCopy = () => currentAppsCopy();
  const misc = () => currentMiscCopy();
  // The step bar has no room for "(optional)".
  const keyLabel = () => stripStep(copy().sshKey).replace(/\s*[(（].*$/, "");
  const steps = () => [free().stepServer, order().stepSystem, appsCopy().summaryApp, keyLabel(), free().stepSend];

  const hosts = useHosts();
  const [hostId, setHostId] = createSignal<string | undefined>(undefined);
  const [distro, setDistro] = createSignal(distributions.find((item) => item.support === "Recommended")?.name ?? distributions[0].name);
  const [appSlug, setAppSlug] = createSignal<string | null>(null);
  const [appDomain, setAppDomain] = createSignal("");
  const [hostIp, setHostIp] = createSignal("");
  const [sshKey, setSshKey] = createSignal("");
  const [accepted, setAccepted] = createSignal(false);
  const [submitting, setSubmitting] = createSignal(false);
  const [problem, setProblem] = createSignal<Problem | null>(null);
  const [lockedWarning, setLockedWarning] = createSignal(false);

  const [step, setStep] = createSignal(0);
  const [reached, setReached] = createSignal(0);
  let stepsRef: HTMLDivElement | undefined;
  scrollToStep(step, () => stepsRef);
  const lastStep = () => step() === FREE_VPS_STEPS.send;
  const goToStep = (index: number) => {
    if (submitting()) return;
    // A key the server would refuse is said here, before the last step.
    if (index > FREE_VPS_STEPS.key && !validSshKey(sshKey())) {
      goToStep(FREE_VPS_STEPS.key);
      setProblem(FREE_VPS_PROBLEMS.invalid_request);
      return;
    }
    setStep(index);
    setReached((value) => Math.max(value, index));
    setProblem(null);
    setLockedWarning(false);
  };

  const chosenHost = () => hosts()?.find((host) => host.id === hostId());
  // No server chosen (still loading, or none has room): nobody goes on for nothing.
  // The list could not be read: no server is sent, and the portal uses its default one, as the page says.
  const nextLocked = () => !hostId() && hosts()?.length !== 0;

  const chosenApp = () => findApp(appSlug());
  // The app's domain must point to the chosen server, so another server asks for a new check.
  const domainEndpoint = () => `/api/domains/check${hostId() ? `?hostId=${encodeURIComponent(hostId()!)}` : ""}`;
  const appDns = dnsCheck(domainEndpoint);
  const domainBlocked = () => Boolean(chosenApp() && !appDns.verified(appDomain()));
  createEffect(on(domainEndpoint, () => appDns.reset(), { defer: true }));
  createEffect(() => {
    if (!chosenApp()) return;
    let cancelled = false;
    onCleanup(() => {
      cancelled = true;
    });
    setHostIp("");
    portalFetch(domainEndpoint())
      .then((response) => (response.ok ? response.json() : null))
      .then((result) => {
        if (!cancelled && typeof result?.expected === "string") setHostIp(result.expected);
      })
      .catch(() => null);
  });
  // Another system can make the chosen app unavailable: fall back to None.
  createEffect(() => {
    const slug = appSlug();
    if (slug && !isAppSelectable(slug, FREE_VPS_RESOURCES, distro())) setAppSlug(null);
  });

  const canSend = () => accepted() && !domainBlocked() && !submitting();

  async function send() {
    if (submitting()) return;
    if (domainBlocked()) {
      goToStep(FREE_VPS_STEPS.app);
      document.getElementById("free-app-domain")?.focus();
      return;
    }
    if (!canSend()) {
      setLockedWarning(true);
      return;
    }
    setSubmitting(true);
    setProblem(null);
    const form = new FormData();
    form.set("distribution", distro());
    form.set("hostname", shortName());
    if (sshKey().trim()) form.set("sshPublicKey", sshKey().trim());
    if (hostId()) form.set("hostId", hostId()!);
    form.set("acceptUse", "yes");
    if (chosenApp()) {
      form.set("appSlug", chosenApp()!.slug);
      form.set("appDomain", domainInputKey(appDomain()));
    }
    const response = await portalFetch("/api/free-vps/requests", { method: "POST", body: form }).catch(() => null);
    if (response?.status === 401) {
      window.location.href = FREE_VPS_SIGN_IN_URL;
      return;
    }
    if (response?.ok) {
      await props.onSent();
      setSubmitting(false);
      return;
    }
    const payload = await response?.json().catch(() => null);
    const code = String(payload?.code ?? "");
    const found = freeVpsProblem(code);
    // Without an answer the request may still have arrived: the page then shows it instead of the steps.
    if (!response || code === "free_vps_request_pending" || code === "free_vps_already_used") await props.onSent();
    setSubmitting(false);
    if (found.invitationEnded) {
      props.onInvitationEnded(found);
      return;
    }
    if (found.step !== undefined) goToStep(found.step);
    if (found.step === FREE_VPS_STEPS.app) appDns.reset();
    setProblem(found);
  }

  const summaryRows = (): Array<[string, JSX.Element]> => {
    const app = chosenApp();
    const host = chosenHost();
    const place = placeLabel(host?.countryCode, host?.continentCode);
    return [
      // Each part keeps its own direction: the disk size is translated, the rest is not.
      [
        copy().planLabel,
        <>
          <bdi>{FREE_VPS.name}</bdi> · <bdi>{FREE_VPS.vcpu}</bdi>, <bdi>{FREE_VPS.ram}</bdi>, <bdi>{misc().freeVpsDisk}</bdi>
        </>,
      ],
      ...(host ? ([[currentHostsCopy().serverLocation, host.name]] as Array<[string, JSX.Element]>) : []),
      ...(place ? ([[stripStep(copy().region), place]] as Array<[string, JSX.Element]>) : []),
      [stripStep(copy().operatingSystem), distro()],
      [appsCopy().summaryApp, app ? app.name : appsCopy().none],
      ...(app ? ([[appsCopy().appAddressTitle, domainBlocked() ? appsCopy().modeOwn : domainInputKey(appDomain())]] as Array<[string, JSX.Element]>) : []),
      [keyLabel(), sshKey().trim() ? copy().provided : appsCopy().none],
    ];
  };

  const mainButton = (className?: string) => (
    <Show
      when={lastStep()}
      fallback={
        <Button data-kh-track="free_vps_steps.replace" class={`${className ?? ""}${nextLocked() ? " kd-order-cta--locked" : ""}`} icon={ChevronRight16} disabled={nextLocked()} onClick={() => goToStep(step() + 1)}>
          {order().next.replace("{{step}}", steps()[step() + 1] ?? "")}
        </Button>
      }
    >
      <Button data-kh-track="free_vps_steps.send" class={`${className ?? ""}${canSend() ? "" : " kd-order-cta--locked"}`} icon={ChevronRight16} aria-disabled={!canSend() || undefined} onClick={() => void send()}>
        {submitting() ? currentHostsCopy().sendingRequest : free().send}
      </Button>
    </Show>
  );

  // The link sits where each language needs it; its name is read in the JSX, so it follows the translation file.
  const consentParts = () => free().acceptUse.split(/(\{\{terms\}\})/);

  return (
    <div class="kd-split kd-order kd-order--summary-steps">
      <div class="kd-stack" ref={stepsRef}>
        <ProgressIndicator data-kh-track="free_vps_steps.go_to_step" class="kd-steps" steps={steps()} current={step()} spaceEqually canSelect={(index) => index <= reached() && !submitting()} onSelect={goToStep} />

        <Switch>
          <Match when={step() === FREE_VPS_STEPS.server}>
            <Panel title={currentHostsCopy().serverLocation}>
              <ServerLocation plan="free" hostId={hostId()} onChange={setHostId} name="free-host" />
            </Panel>
            <Panel title={misc().freeVpsHowFree}>
              <FreeVpsRules />
            </Panel>
          </Match>

          <Match when={step() === FREE_VPS_STEPS.system}>
            <Panel title={stripStep(copy().operatingSystem)}>
              <OsPicker distro={distro()} onChange={setDistro} ramMb={FREE_VPS_RESOURCES.ramMb} />
            </Panel>
          </Match>

          <Match when={step() === FREE_VPS_STEPS.app}>
            <Panel title={stripStep(appsCopy().sectionTitle)} description={free().appHelp}>
              <AppCatalogPicker copy={appsCopy()} value={appSlug()} onChange={setAppSlug} resources={FREE_VPS_RESOURCES} distribution={distro()} />
              <Show when={chosenApp()}>
                {(app) => (
                  <div class="kd-order-choice kd-order-app">
                    <AppChoiceDetails app={app()} copy={appsCopy()} fit={appFit(app(), FREE_VPS_RESOURCES)} />
                    <div class="kd-order-app__address">
                      <h3 class="kd-order-app__title">{appsCopy().appAddressTitle}</h3>
                      <DomainChoice idPrefix="free-app" copy={appsCopy()} domain={appDomain()} onDomainChange={setAppDomain} dns={appDns} ip={hostIp()} ownLastStep={appsCopy().ownStep3App} />
                    </div>
                  </div>
                )}
              </Show>
            </Panel>
          </Match>

          <Match when={step() === FREE_VPS_STEPS.key}>
            <Panel title={stripStep(copy().sshKey)}>
              <TextArea
                id="free-ssh"
                label={stripStep(copy().sshKey)}
                hideLabel
                rows={4}
                dir="ltr"
                placeholder="ssh-ed25519 AAAA..."
                value={sshKey()}
                onValue={setSshKey}
                helper={misc().freeVpsSshKeyHelp}
              />
            </Panel>
          </Match>

          <Match when={lastStep()}>
            <Panel title={free().stepSend}>
              <Checkbox data-kh-track="free_vps_steps.set_accepted"
                id="free-accept-use"
                checked={accepted()}
                onChange={setAccepted}
                disabled={submitting()}
                label={
                  <For each={consentParts()}>
                    {(part) =>
                      part === "{{terms}}" ? (
                        <a data-kh-track="free_vps_steps.terms_link" class="cds--link cds--link--inline" href="https://kmerhosting.com/terms" target="_blank" rel="noopener noreferrer">
                          {order().termsOfService}
                        </a>
                      ) : (
                        part
                      )
                    }
                  </For>
                }
              />
              <p class="kd-muted">{currentHostsCopy().reviewTime}</p>
            </Panel>
          </Match>
        </Switch>

        <Show when={problem()}>{(found) => <InlineNotification class="kd-order-warning" kind="error" lowContrast hideCloseButton role="alert" title={found().text(free(), currentHostsCopy())} />}</Show>
        <Show when={lockedWarning() && !accepted()}>
          <InlineNotification class="kd-order-warning" kind="warning" lowContrast hideCloseButton role="alert" title={free().sendLocked} />
        </Show>

        <div class="kd-steps-nav">
          <Show when={step() > 0} fallback={<span />}>
            <Button data-kh-track="free_vps_steps.back" kind="secondary" icon={ChevronLeft16} disabled={submitting()} onClick={() => goToStep(step() - 1)}>
              {copy().back}
            </Button>
          </Show>
          {mainButton()}
        </div>
      </div>

      <aside class="kd-order-aside">
        <Panel title={copy().orderSummary}>
          <dl class="kd-dl kd-dl--compact">
            <For each={summaryRows()}>
              {([label, value]) => (
                <div>
                  <dt>{label}</dt>
                  <dd>{value}</dd>
                </div>
              )}
            </For>
          </dl>
          <div class="kd-order-total">
            <span class="kd-order-total__value">{money(0)}</span>
            <span class="kd-muted">{misc().freeVpsPanelHelp}</span>
          </div>
          {/* Wide screens: the summary carries the step buttons, as on the paid order. */}
          <div class="kd-order-actions kd-order-steps">
            {mainButton("kd-order-cta")}
            <Button data-kh-track="free_vps_steps.back_2"
              kind="secondary"
              icon={ChevronLeft16}
              onClick={() => goToStep(step() - 1)}
              class={step() === 0 ? "kd-order-steps__back--hidden" : undefined}
              aria-hidden={step() === 0 || undefined}
              tabIndex={step() === 0 ? -1 : undefined}
              disabled={step() === 0 || submitting()}
            >
              {copy().back}
            </Button>
          </div>
          <Show when={domainBlocked()}>
            <p class="kd-order-blocked" role="status">
              <Icon icon={WarningFilled16} />
              {appsCopy().dnsCheckFirst}
            </p>
          </Show>
        </Panel>
      </aside>
    </div>
  );
}

/** "How it stays free". */
export function FreeVpsRules() {
  const misc = () => currentMiscCopy();
  return (
    <ul class="kd-free-vps__list">
      <li>{misc().freeVpsRule1}</li>
      <li>{misc().freeVpsRule2}</li>
      <li>{misc().freeVpsRule3}</li>
      <li>{misc().freeVpsRule4}</li>
    </ul>
  );
}
