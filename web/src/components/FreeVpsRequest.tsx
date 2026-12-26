import { For, Show, createSignal } from "solid-js";
import { useNavigate } from "@solidjs/router";
import { Button, InlineNotification, Modal, TextArea } from "@/components/ui/carbon";
import { Panel, StatusDot, type StatusTone } from "@/components/dashboard/ui";
import { currentHostsCopy, fillHosts } from "@/lxc-hosts-i18n";
import { currentAppsCopy } from "@/lxc-apps-i18n";
import { findApp } from "@/data/apps";
import { currentMiscCopy } from "@/lxc-misc-i18n";
import { freeVpsRequestState } from "@/lib/free-vps-request";
import { loadHosts } from "@/lib/hosts";
import ChevronRight16 from "@carbon/icons/es/chevron--right/16";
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

const date = (value?: string | null) => (value ? new Date(value).toLocaleString() : "");

export function FreeVpsRequestPanel(props: { request: FreeVpsRequest; onChanged: () => void; onNewRequest?: () => void; compact?: boolean }) {
  const navigate = useNavigate();
  const copy = () => currentHostsCopy();
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  const [hostName, setHostName] = createSignal<string | null>(null);
  void loadHosts().then((list) => setHostName(list?.find((h) => h.id === props.request.hostId)?.name ?? null));

  const req = () => props.request;
  const state = () => freeVpsRequestState(req());
  const steps = (): Array<{ label: string; tone: StatusTone; when?: string | null }> => {
    const c = copy();
    const r = req();
    const out: Array<{ label: string; tone: StatusTone; when?: string | null }> = [
      { label: c.tlSent, tone: "positive", when: r.createdAt },
      { label: c.tlReview, tone: r.status === "pending" ? "information" : "positive" },
    ];
    if (r.status === "rejected") out.push({ label: c.tlRejected, tone: "negative", when: r.reviewedAt });
    else if (state() === "suspended") out.push({ label: currentMiscCopy().filterSuspended, tone: "negative" });
    else out.push({ label: c.tlReady, tone: state() === "ready" ? "positive" : r.status === "approved" ? "information" : "neutral" });
    return out;
  };
  const lead = () => {
    const c = copy();
    if (req().status === "pending") return c.requestPending;
    if (req().status === "rejected") return c.requestRejected;
    if (state() === "suspended") {
      const removal = req().deleteAt;
      return removal ? fillHosts(c.requestSuspendedUntil, { date: date(removal) }) : c.requestSuspended;
    }
    return state() === "ready" ? c.requestReady : c.requestApproved;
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

  return (
    <Panel title={copy().myRequest}>
      <div class="kd-stack">
        <p>{lead()}</p>
        <Show when={req().status === "pending"}>
          <span class="kd-muted">{copy().reviewTime}</span>
        </Show>
        <ol class="kd-request-steps">
          <For each={steps()}>
            {(step) => (
              <li>
                <StatusDot tone={step.tone}>{step.label}</StatusDot>
                <Show when={step.when}>
                  <span class="kd-request-steps__date">{date(step.when)}</span>
                </Show>
              </li>
            )}
          </For>
        </ol>
        <Show when={req().status === "rejected" && req().rejectReason}>
          <InlineNotification kind="error" lowContrast hideCloseButton title={fillHosts(copy().rejectReason, { reason: req().rejectReason })} />
        </Show>
        <Show when={!props.compact}>
          <span class="kd-muted">
            {req().hostname} · {req().distribution}
            <Show when={hostName()}>{` · ${fillHosts(copy().requestServer, { name: hostName() })}`}</Show>
          </span>
          <Show when={req().appSlug}>
            {(slug) => (
              <span class="kd-muted">
                {currentAppsCopy().summaryApp}: {findApp(slug())?.name ?? slug()}
                <Show when={req().appDomain}>{(domain) => <> · <bdi>{domain()}</bdi></>}</Show>
              </span>
            )}
          </Show>
        </Show>
        <Show when={error()}>{(text) => <InlineNotification kind="error" lowContrast hideCloseButton title={text()} />}</Show>
        <div class="kd-button-row">
          <Show when={req().instanceId}>
            <Button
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
            <Button kind="tertiary" disabled={busy()} onClick={() => setAskCancel(true)}>
              {busy() ? copy().cancelling : copy().cancelRequest}
            </Button>
          </Show>
          <Show when={req().status === "rejected" && props.onNewRequest}>
            <Button kind="tertiary" onClick={() => props.onNewRequest?.()}>
              {copy().newRequest}
            </Button>
          </Show>
        </div>
      </div>
      <Show when={askCancel()}>
        <Modal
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
                  <button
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
