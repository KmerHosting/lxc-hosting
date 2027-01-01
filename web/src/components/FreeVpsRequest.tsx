import { For, Show, createSignal } from "solid-js";
import { useNavigate } from "@solidjs/router";
import { Button, InlineNotification, Modal, TextArea } from "@/components/ui/carbon";
import { Icon } from "@/components/ui/icon";
import { Fact, Panel } from "@/components/dashboard/ui";
import { currentHostsCopy, fillHosts } from "@/lxc-hosts-i18n";
import { currentAppsCopy } from "@/lxc-apps-i18n";
import { findApp } from "@/data/apps";
import { currentMiscCopy } from "@/lxc-misc-i18n";
import { freeVpsRequestState } from "@/lib/free-vps-request";
import { loadHosts } from "@/lib/hosts";
import { locale } from "@/locale";
import { say } from "@/portal-text";
import CheckmarkOutline16 from "@carbon/icons/es/checkmark--outline/16";
import ChevronRight16 from "@carbon/icons/es/chevron--right/16";
import ErrorOutline16 from "@carbon/icons/es/error--outline/16";
import InProgress16 from "@carbon/icons/es/in-progress/16";
import RadioButton16 from "@carbon/icons/es/radio-button/16";
import { portalFetch } from "@/lib/portal-fetch";

// GET /api/free-vps/requests/me
export type FreeVpsRequest = {
  id: string;
  status: "pending" | "approved" | "rejected" | "cancelled";
  hostId: string;
  distribution: string;
  hostname: string;
  appSlug?: string | null;
  appDomain?: string | null;
  rejectReason?: string | null;
  createdAt: string;
  reviewedAt?: string | null;
  orderId?: string | null;
  instanceId?: string | null;
  instanceStatus?: string | null;
  deleteAt?: string | null;
};

/** The latest request, or null (none, cancelled or not readable). */
export function useFreeVpsRequest() {
  const [request, setRequest] = createSignal<FreeVpsRequest | null>(null);
  const [loaded, setLoaded] = createSignal(false);
  const reload = async () => {
    const payload = await portalFetch("/api/free-vps/requests/me")
      .then((r) => (r.ok ? r.json() : null))
      .catch(() => null);
    const next = (payload?.request ?? null) as FreeVpsRequest | null;
    setRequest(next && next.status !== "cancelled" ? next : null);
    setLoaded(true);
  };
  void reload();
  return { request, loaded, reload };
}

const date = (value?: string | null) => (value ? new Date(value).toLocaleString(locale(), { dateStyle: "medium", timeStyle: "short" }) : "");

type StepState = "done" | "current" | "todo" | "failed";
const stepIcon = { done: CheckmarkOutline16, current: InProgress16, todo: RadioButton16, failed: ErrorOutline16 };

export function FreeVpsRequestPanel(props: { request: FreeVpsRequest; onChanged: () => void; onNewRequest?: () => void; compact?: boolean }) {
  const navigate = useNavigate();
  const copy = () => currentHostsCopy();
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  const [hostName, setHostName] = createSignal<string | null>(null);
  void loadHosts().then((list) => setHostName(list?.find((h) => h.id === props.request.hostId)?.name ?? null));

  const req = () => props.request;
  const state = () => freeVpsRequestState(req());
  const steps = (): Array<{ label: string; state: StepState; when?: string | null }> => {
    const c = copy();
    const r = req();
    const out: Array<{ label: string; state: StepState; when?: string | null }> = [
      { label: c.tlSent, state: "done", when: r.createdAt },
      { label: c.tlReview, state: r.status === "pending" ? "current" : "done" },
    ];
    if (r.status === "rejected") out.push({ label: c.tlRejected, state: "failed", when: r.reviewedAt });
    else if (state() === "suspended") out.push({ label: currentMiscCopy().filterStopped, state: "failed" });
    else out.push({ label: c.tlReady, state: state() === "ready" ? "done" : r.status === "approved" ? "current" : "todo" });
    return out;
  };
  /** One sentence under the title, only when it says more than the last step. */
  const lead = () => {
    const c = copy();
    if (req().status === "pending") return `${c.requestPending} ${c.reviewTime}`;
    if (state() === "suspended") {
      const removal = req().deleteAt;
      return removal ? fillHosts(c.requestSuspendedUntil, { date: date(removal) }) : c.requestSuspended;
    }
    return state() === "creating" ? c.requestApproved : undefined;
  };

  // Cancel dialog: optional reason, quick-pick chips plus free text.
  const [askCancel, setAskCancel] = createSignal(false);
  const [picked, setPicked] = createSignal<string[]>([]);
  const [note, setNote] = createSignal("");
  const chips = () => {
    const c = copy();
    return [c.cancelChipSlow, c.cancelChipProvider, c.cancelChipMistake, c.cancelChipNoNeed, c.cancelChipLocation, c.cancelChipSystem];
  };
  const togglePick = (chip: string) => setPicked((list) => (list.includes(chip) ? list.filter((x) => x !== chip) : [...list, chip]));
  const reason = () => [...picked(), note().trim()].filter(Boolean).join("; ").slice(0, 500);

  async function cancel() {
    setBusy(true);
    setError(null);
    const response = await portalFetch(`/api/free-vps/requests/${encodeURIComponent(req().id)}`, {
      method: "DELETE",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ reason: reason() }),
    }).catch(() => null);
    setBusy(false);
    setAskCancel(false);
    if (!response?.ok) {
      setError(copy().cancelFailed);
      return;
    }
    props.onChanged();
  }

  const hasAction = () => Boolean(req().instanceId) || req().status === "pending" || Boolean(req().status === "rejected" && props.onNewRequest);
  const actions = () => (
    <div class="kd-button-row">
      <Show when={req().instanceId}>
        <Button data-kh-track="free_vps_request_panel.open_vps"
          icon={ChevronRight16}
          href={`/dashboard/instances/${req().instanceId}`}
          onClick={(event) => {
            if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey || event.button !== 0) return;
            event.preventDefault();
            navigate(`/dashboard/instances/${encodeURIComponent(String(req().instanceId))}`);
          }}
        >
          {copy().openVps}
        </Button>
      </Show>
      <Show when={req().status === "pending"}>
        <Button data-kh-track="free_vps_request_panel.cancel_request" kind="tertiary" disabled={busy()} onClick={() => setAskCancel(true)}>
          {busy() ? copy().cancelling : copy().cancelRequest}
        </Button>
      </Show>
      <Show when={req().status === "rejected" && props.onNewRequest}>
        <Button data-kh-track="free_vps_request_panel.new_request" kind="tertiary" onClick={() => props.onNewRequest?.()}>
          {copy().newRequest}
        </Button>
      </Show>
    </div>
  );

  return (
    <Panel class="kd-request" title={copy().myRequest} description={lead()} aside={hasAction() ? actions() : undefined}>
      <ol class="kd-request-steps">
        <For each={steps()}>
          {(step) => (
            <li class={`kd-request-step kd-request-step--${step.state}`} aria-current={step.state === "current" ? "step" : undefined}>
              <Icon icon={stepIcon[step.state]} />
              <span class="kd-request-step__label">{step.label}</span>
              <Show when={step.when}>
                <span class="kd-request-step__date">{date(step.when)}</span>
              </Show>
            </li>
          )}
        </For>
      </ol>
      <Show when={req().status === "rejected" && req().rejectReason}>
        <InlineNotification kind="error" lowContrast hideCloseButton title={fillHosts(copy().rejectReason, { reason: req().rejectReason })} />
      </Show>
      <Show when={error()}>{(text) => <InlineNotification kind="error" lowContrast hideCloseButton title={text()} />}</Show>
      <Show when={!props.compact}>
        <dl class="kd-facts">
          <Fact label={say("Name")}>{req().hostname}</Fact>
          <Fact label={say("Operating system")}>{req().distribution}</Fact>
          <Show when={hostName()}>{(name) => <Fact label={copy().serverLocation}>{name()}</Fact>}</Show>
          <Show when={req().appSlug}>
            {(slug) => (
              <Fact label={currentAppsCopy().summaryApp}>
                {findApp(slug())?.name ?? slug()}
                <Show when={req().appDomain}>{(domain) => <> · <bdi>{domain()}</bdi></>}</Show>
              </Fact>
            )}
          </Show>
        </dl>
      </Show>
      <Show when={askCancel()}>
        <Modal data-kh-track="free_vps_request_panel.cancel_dialog_title"
          size="sm"
          danger
          heading={copy().cancelDialogTitle}
          onClose={() => setAskCancel(false)}
          primaryText={busy() ? copy().cancelling : copy().cancelDialogConfirm}
          secondaryText={copy().cancelDialogKeep}
          primaryDisabled={busy()}
          onPrimary={() => void cancel()}
        >
          <div class="kd-stack">
            <p>{copy().cancelReasonLabel}</p>
            <span class="kd-muted">{copy().cancelReasonHelp}</span>
            <div class="kd-button-row" role="group" aria-label={copy().cancelReasonLabel}>
              <For each={chips()}>
                {(chip) => (
                  <button data-kh-track="free_vps_request_panel.pick"
                    type="button"
                    class={`cds--tag cds--tag--selectable${picked().includes(chip) ? " cds--tag--selectable-selected cds--tag--blue" : " cds--tag--gray"}`}
                    aria-pressed={picked().includes(chip)}
                    onClick={() => togglePick(chip)}
                  >
                    <span class="cds--tag__label">{chip}</span>
                  </button>
                )}
              </For>
            </div>
            <TextArea label={copy().cancelReasonLabel} hideLabel placeholder={copy().cancelReasonPlaceholder} maxLength={500} rows={3} value={note()} onValue={setNote} />
          </div>
        </Modal>
      </Show>
    </Panel>
  );
}
