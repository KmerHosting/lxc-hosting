import { For, Show, createSignal } from "solid-js";
import { useNavigate } from "@solidjs/router";
import { Button, InlineNotification } from "@/components/ui/carbon";
import { Panel, StatusDot, type StatusTone } from "@/components/dashboard/ui";
import { currentHostsCopy, fillHosts } from "@/lxc-hosts-i18n";
import { loadHosts } from "@/lib/hosts";
import ChevronRight16 from "@carbon/icons/es/chevron--right/16";

// GET /api/free-vps/requests/me
export type FreeVpsRequest = {
  id: string;
  status: "pending" | "approved" | "rejected" | "cancelled";
  hostId: string;
  distribution: string;
  hostname: string;
  shareNote?: string | null;
  rejectReason?: string | null;
  createdAt: string;
  reviewedAt?: string | null;
  orderId?: string | null;
  instanceId?: string | null;
  instanceStatus?: string | null;
};

/** The latest request, or null (none, cancelled or not readable). */
export function useFreeVpsRequest() {
  const [request, setRequest] = createSignal<FreeVpsRequest | null>(null);
  const [loaded, setLoaded] = createSignal(false);
  // Country the server already knows for this user (share link language), or null.
  const [shareCountry, setShareCountry] = createSignal<string | null>(null);
  const reload = async () => {
    const payload = await fetch("/api/free-vps/requests/me")
      .then((r) => (r.ok ? r.json() : null))
      .catch(() => null);
    const next = (payload?.request ?? null) as FreeVpsRequest | null;
    setRequest(next && next.status !== "cancelled" ? next : null);
    setShareCountry(typeof payload?.share?.country === "string" ? payload.share.country : null);
    setLoaded(true);
  };
  void reload();
  return { request, loaded, reload, shareCountry };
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
  const ready = () => req().status === "approved" && req().instanceStatus === "running";
  const steps = (): Array<{ label: string; tone: StatusTone; when?: string | null }> => {
    const c = copy();
    const r = req();
    const out: Array<{ label: string; tone: StatusTone; when?: string | null }> = [
      { label: c.tlSent, tone: "positive", when: r.createdAt },
      { label: c.tlReview, tone: r.status === "pending" ? "information" : "positive" },
    ];
    if (r.status === "rejected") out.push({ label: c.tlRejected, tone: "negative", when: r.reviewedAt });
    else out.push({ label: c.tlApproved, tone: r.status === "approved" ? "positive" : "neutral", when: r.status === "approved" ? r.reviewedAt : null });
    if (r.status !== "rejected") out.push({ label: c.tlReady, tone: ready() ? "positive" : r.status === "approved" ? "information" : "neutral" });
    return out;
  };
  const lead = () => {
    const c = copy();
    if (req().status === "pending") return c.requestPending;
    if (req().status === "rejected") return c.requestRejected;
    return ready() ? c.requestReady : c.requestApproved;
  };

  async function cancel() {
    setBusy(true);
    setError(null);
    const response = await fetch(`/api/free-vps/requests/${encodeURIComponent(req().id)}`, { method: "DELETE" }).catch(() => null);
    setBusy(false);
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
        </Show>
        <Show when={error()}>{(text) => <InlineNotification kind="error" lowContrast hideCloseButton title={text()} />}</Show>
        <div class="kd-share-actions">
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
            <Button kind="tertiary" disabled={busy()} onClick={() => void cancel()}>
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
    </Panel>
  );
}
