import { For, Match, Show, Switch, createEffect, createSignal, on, onCleanup, type JSX } from "solid-js";
import { Panel, money } from "@/components/dashboard/ui";
import { Button, Checkbox, InlineNotification, ProgressIndicator, TextArea } from "@/components/ui/carbon";
import { Icon } from "@/components/ui/icon";
import { AppCatalogPicker, AppChoiceDetails, isAppSelectable } from "@/components/apps/AppCatalogPicker";
import { DomainChoice, dnsCheck, domainInputKey } from "@/components/apps/DomainChoice";
import { OsPicker } from "@/components/OsPicker";
import { ScreenshotField } from "@/components/ScreenshotField";
import { ServerLocation } from "@/components/ServerLocation";
import { appFit, findApp, FREE_VPS_RESOURCES } from "@/data/apps";
import { distributions, FREE_VPS } from "@/data/plans";
import { FREE_VPS_HOST_ID, FREE_VPS_PROBLEMS, FREE_VPS_STEPS, freeVpsProblem, validSshKey } from "@/lib/free-vps-form";
import { useHosts } from "@/lib/hosts";
import { portalFetch } from "@/lib/portal-fetch";
import { placeLabel } from "@/lib/region";
import { SCREENSHOT_COUNT, type Screenshot } from "@/lib/screenshots";
import { shareNetworks, shareUrl } from "@/lib/share-networks";
import { scrollToStep } from "@/lib/step-scroll";
import { copyText } from "@/lib/terminal-tools";
import { FREE_VPS_SIGN_IN_URL } from "@/lib/waitlist-intent";
import { locale } from "@/locale";
import { currentAppsCopy } from "@/lxc-apps-i18n";
import { currentFreeVpsCopy } from "@/lxc-free-vps-i18n";
import { currentHostsCopy } from "@/lxc-hosts-i18n";
import { currentMiscCopy } from "@/lxc-misc-i18n";
import { currentOrderCopy, stripStep } from "@/lxc-order-i18n";
import { currentProvisionCopy } from "@/lxc-provision-i18n";
import ChevronLeft16 from "@carbon/icons/es/chevron--left/16";
import ChevronRight16 from "@carbon/icons/es/chevron--right/16";
import Copy16 from "@carbon/icons/es/copy/16";
import WarningFilled16 from "@carbon/icons/es/warning--filled/16";

type Problem = ReturnType<typeof freeVpsProblem>;

const shortName = () => `free-${crypto.randomUUID().replace(/-/g, "").slice(0, 6)}`;

/**
 * The request of an invited customer, in the steps of the paid order: server, system, app, SSH key,
 * then share and send. Every choice is kept here, so going back loses nothing.
 */
export function FreeVpsSteps(props: { onSent: () => Promise<unknown>; onInvitationEnded: (problem: Problem) => void }) {
  const free = () => currentFreeVpsCopy();
  const copy = () => currentProvisionCopy();
  const order = () => currentOrderCopy();
  const appsCopy = () => currentAppsCopy();
  const misc = () => currentMiscCopy();
  // The step bar has no room for "(optional)".
  const keyLabel = () => stripStep(copy().sshKey).replace(/\s*[(（].*$/, "");
  const steps = () => [free().stepServer, order().stepSystem, appsCopy().summaryApp, keyLabel(), free().stepShare];

  const hosts = useHosts();
  const [hostId, setHostId] = createSignal<string | undefined>(undefined);
  const [distro, setDistro] = createSignal(distributions.find((item) => item.support === "Recommended")?.name ?? distributions[0].name);
  const [appSlug, setAppSlug] = createSignal<string | null>(null);
  const [appDomain, setAppDomain] = createSignal("");
  const [hostIp, setHostIp] = createSignal("");
  const [sshKey, setSshKey] = createSignal("");
  const [shots, setShots] = createSignal<Screenshot[]>([]);
  const [preparing, setPreparing] = createSignal(false);
  const [accepted, setAccepted] = createSignal(false);
  const [copied, setCopied] = createSignal<string | null>(null);
  const [submitting, setSubmitting] = createSignal(false);
  const [problem, setProblem] = createSignal<Problem | null>(null);
  const [lockedWarning, setLockedWarning] = createSignal(false);

  const [step, setStep] = createSignal(0);
  const [reached, setReached] = createSignal(0);
  let stepsRef: HTMLDivElement | undefined;
  scrollToStep(step, () => stepsRef);
  const lastStep = () => step() === FREE_VPS_STEPS.share;
  const goToStep = (index: number) => {
    if (submitting()) return;
    // A key the server would refuse is said here, before the customer shares anything.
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

  // The list could not be read: the request goes to the recommended server, as the page says.
  const chosenHostId = () => hostId() ?? (hosts()?.length === 0 ? FREE_VPS_HOST_ID : undefined);
  const chosenHost = () => hosts()?.find((host) => host.id === hostId());
  // No server chosen (still loading, or none has room): nobody goes on to share for nothing.
  const nextLocked = () => !chosenHostId();

  const chosenApp = () => findApp(appSlug());
  // The app's domain must point to the chosen server, so another server asks for a new check.
  const domainEndpoint = () => `/api/domains/check${chosenHostId() ? `?hostId=${encodeURIComponent(chosenHostId()!)}` : ""}`;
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

  onCleanup(() => {
    for (const shot of shots()) URL.revokeObjectURL(shot.url);
  });

  let copiedTimer: ReturnType<typeof setTimeout> | undefined;
  onCleanup(() => clearTimeout(copiedTimer));
  async function copyMessage(button: string) {
    try {
      await copyText(`${free().shareText}\n${shareUrl(locale())}`);
      setCopied(button);
      clearTimeout(copiedTimer);
      copiedTimer = setTimeout(() => setCopied(null), 2000);
    } catch {
      // Clipboard refused: the message stays selectable in the field.
    }
  }

  const shareReady = () => shots().length === SCREENSHOT_COUNT && !preparing() && accepted();
  const canSend = () => shareReady() && !domainBlocked() && !submitting();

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
    if (chosenHostId()) form.set("hostId", chosenHostId()!);
    form.set("acceptUse", "yes");
    if (chosenApp()) {
      form.set("appSlug", chosenApp()!.slug);
      form.set("appDomain", domainInputKey(appDomain()));
    }
    shots().forEach((shot, index) => form.set(index === 0 ? "screenshot" : `screenshot${index + 1}`, shot.file));
    // portalFetch never sends a file twice.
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
    const found = freeVpsProblem(code, response?.status ?? 0);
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
      [keyLabel(), sshKey().trim() ? copy().provided : copy().temporaryPassword],
    ];
  };

  const mainButton = (className?: string) => (
    <Show
      when={lastStep()}
      fallback={
        <Button class={`${className ?? ""}${nextLocked() ? " kd-order-cta--locked" : ""}`} icon={ChevronRight16} disabled={nextLocked()} onClick={() => goToStep(step() + 1)}>
          {order().next.replace("{{step}}", steps()[step() + 1] ?? "")}
        </Button>
      }
    >
      <Button class={`${className ?? ""}${canSend() ? "" : " kd-order-cta--locked"}`} icon={ChevronRight16} aria-disabled={!canSend() || undefined} onClick={() => void send()}>
        {submitting() ? currentHostsCopy().sendingRequest : free().send}
      </Button>
    </Show>
  );

  const shareButton = (name: string, href?: string) => (
    <Show
      when={href}
      fallback={
        <Button kind="tertiary" size="md" onClick={() => void copyMessage(name)}>
          {copied() === name ? appsCopy().copied : name}
        </Button>
      }
    >
      <Button kind="tertiary" size="md" href={href} target="_blank" rel="noopener noreferrer">
        {name}
      </Button>
    </Show>
  );

  // The link sits where each language needs it; its name is read in the JSX, so it follows the translation file.
  const consentParts = () => free().acceptUse.split(/(\{\{terms\}\})/);

  return (
    <div class="kd-split kd-order kd-order--summary-steps">
      <div class="kd-stack" ref={stepsRef}>
        <ProgressIndicator class="kd-steps" steps={steps()} current={step()} spaceEqually canSelect={(index) => index <= reached() && !submitting()} onSelect={goToStep} />

        <Switch>
          <Match when={step() === FREE_VPS_STEPS.server}>
            <Panel title={currentHostsCopy().serverLocation}>
              <ServerLocation plan="free" hostId={hostId()} onChange={setHostId} name="free-host" preferred={FREE_VPS_HOST_ID} />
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
            <Panel title={free().shareMessage}>
              <p>{free().shareIntro}</p>
              <TextArea id="free-share-text" class="kd-share-message" label={free().shareMessage} hideLabel rows={4} dir="auto" readOnly value={`${free().shareText}\n${shareUrl(locale())}`} />
              <div class="kd-button-row">
                <Button size="md" icon={Copy16} onClick={() => void copyMessage("copy")}>
                  {copied() === "copy" ? appsCopy().copied : free().copy}
                </Button>
              </div>
              <div class="kd-share" role="group" aria-label={free().shareOn}>
                <span class="kd-muted">{free().shareOn}</span>
                <div class="kd-button-row">
                  <For each={shareNetworks(locale())}>{(network) => shareButton(network.name, network.href?.(shareUrl(locale()), free().shareText))}</For>
                </div>
              </div>
              <span class="cds--visually-hidden" role="status">
                {copied() ? appsCopy().copied : ""}
              </span>
            </Panel>
            <Panel title={free().shotsTitle} description={free().shotsHelp}>
              <InlineNotification kind="info" lowContrast hideCloseButton title={free().privacy} subtitle={free().shotsDeleted} />
              <ScreenshotField shots={shots()} onChange={setShots} preparing={preparing()} onPreparing={setPreparing} disabled={submitting()} />
              <Checkbox
                id="free-accept-use"
                checked={accepted()}
                onChange={setAccepted}
                disabled={submitting()}
                label={
                  <For each={consentParts()}>
                    {(part) =>
                      part === "{{terms}}" ? (
                        <a class="cds--link cds--link--inline" href="https://kmerhosting.com/terms" target="_blank" rel="noopener noreferrer">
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
        <Show when={lockedWarning() && !shareReady()}>
          <InlineNotification class="kd-order-warning" kind="warning" lowContrast hideCloseButton role="alert" title={free().sendLocked} />
        </Show>

        <div class="kd-steps-nav">
          <Show when={step() > 0} fallback={<span />}>
            <Button kind="secondary" icon={ChevronLeft16} disabled={submitting()} onClick={() => goToStep(step() - 1)}>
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
            <Button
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
