import { For, Show, createSignal } from "solid-js";
import { useNavigate } from "@solidjs/router";
import { Button, Checkbox, InlineNotification, Select, TextArea } from "@/components/ui/carbon";
import { PageHeader, Panel } from "@/components/dashboard/ui";
import { distributions, FREE_VPS, FREE_VPS_RAM_MB, withCodename } from "@/data/plans";
import { FreeVpsRequestPanel, useFreeVpsRequest } from "@/components/FreeVpsRequest";
import { FreeVpsWaitlist } from "@/components/FreeVpsWaitlist";
import { FREE_VPS_SIGN_IN_URL } from "@/lib/waitlist-intent";
import { FreeVpsSkeleton } from "@/components/FreeVpsSkeleton";
import { OsHeavyNotice } from "@/components/OsHeavyNotice";
import { ServerLocation } from "@/components/ServerLocation";
import { currentHostsCopy, fillHosts } from "@/lxc-hosts-i18n";
import { currentMiscCopy } from "@/lxc-misc-i18n";
import ChevronRight16 from "@carbon/icons/es/chevron--right/16";
import Gift16 from "@carbon/icons/es/gift/16";
import { portalFetch } from "@/lib/portal-fetch";

// Free VPS: one small server per account, free indefinitely. The customer picks the server and the OS and
// sends a request (POST /api/free-vps/requests); an administrator approves it, then the portal creates the server.
type InstanceRow = { id: string; hostname: string; planCode: string; status: string };

const ERROR_KEYS: Record<string, "errUsed" | "errPending" | "errRate" | "errClosed" | "errHost" | "errAcceptUse"> = {
  free_vps_already_used: "errUsed",
  free_vps_request_pending: "errPending",
  free_vps_rate_limited: "errRate",
  free_vps_closed: "errClosed",
  host_unavailable: "errHost",
  acceptable_use_required: "errAcceptUse",
};

function shortName() {
  return `free-${crypto.randomUUID().replace(/-/g, "").slice(0, 6)}`;
}

export default function FreeVps() {
  const navigate = useNavigate();
  const copy = () => currentHostsCopy();
  const misc = () => currentMiscCopy();
  const { request, loaded, reload } = useFreeVpsRequest();
  const [distro, setDistro] = createSignal(distributions.find((item) => item.name === "Ubuntu 24.04 LTS")?.name || distributions[0]?.name || "");
  const [sshKey, setSshKey] = createSignal("");
  const [hostId, setHostId] = createSignal<string | undefined>(undefined);
  const [acceptUse, setAcceptUse] = createSignal(false);
  const [existing, setExisting] = createSignal<InstanceRow | null>(null);
  const [loading, setLoading] = createSignal(true);
  const [submitting, setSubmitting] = createSignal(false);
  const [closed, setClosed] = createSignal(false);
  const [newRequest, setNewRequest] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);

  portalFetch("/api/instances")
    .then((response) => (response.ok ? response.json() : { instances: [] }))
    .then((payload: { instances?: InstanceRow[] }) => {
      setExisting((payload.instances || []).find((item) => item.planCode === "free") || null);
    })
    .catch(() => undefined)
    .finally(() => setLoading(false));

  const [statusLoaded, setStatusLoaded] = createSignal(false);
  portalFetch("/api/free-vps/status")
    .then((response) => (response.ok ? response.json() : null))
    .then((payload: { closed?: boolean } | null) => {
      if (payload?.closed) setClosed(true);
    })
    .catch(() => undefined)
    .finally(() => setStatusLoaded(true));

  // Until every answer is in, the page shows a skeleton of the form. Signed-out visitors get the form too.
  const waiting = () => loading() || !loaded() || !statusLoaded();
  const outOfStock = () => FREE_VPS.outOfStock || closed();
  // A pending or approved request blocks a new one; a rejected one allows it.
  const requestBlocks = () => {
    const current = request();
    return Boolean(current && (current.status === "pending" || current.status === "approved"));
  };
  const showForm = () => !existing() && !requestBlocks() && (!request() || newRequest());

  async function submit() {
    setSubmitting(true);
    setError(null);
    const form = new FormData();
    form.set("distribution", distro());
    form.set("hostname", shortName());
    if (sshKey().trim()) form.set("sshPublicKey", sshKey().trim());
    if (hostId()) form.set("hostId", hostId()!);
    form.set("acceptUse", acceptUse() ? "yes" : "no");
    const response = await portalFetch("/api/free-vps/requests", { method: "POST", body: form }).catch(() => null);
    const payload = response ? await response.json().catch(() => ({})) : {};
    if (response?.status === 401) {
      window.location.href = FREE_VPS_SIGN_IN_URL;
      return;
    }
    setSubmitting(false);
    if (!response?.ok) {
      const code = String(payload.code ?? "");
      if (code === "free_vps_closed" || code === "free_vps_sold_out") setClosed(true);
      const key = ERROR_KEYS[code];
      setError(key ? copy()[key] : copy().errGeneric);
      if (code === "free_vps_request_pending" || code === "free_vps_already_used") await reload();
      return;
    }
    setNewRequest(false);
    await reload();
  }

  return (
    <>
      <PageHeader
        title="Free VPS"
        lead={misc().freeVpsLead}
      />
      <div class="kd-split kd-free-vps">
        <div class="kd-stack">
          <Show when={!waiting()} fallback={<FreeVpsSkeleton />}>
            <Show when={existing()}>
              {(current) => (
                <InlineNotification
                  kind="info"
                  lowContrast
                  hideCloseButton
                  title={misc().freeVpsAlready}
                  subtitle={fillHosts(misc().freeVpsAlreadyText, { hostname: current().hostname })}
                />
              )}
            </Show>
            <Show when={request()}>
              {(current) => (
                <FreeVpsRequestPanel
                  request={current()}
                  onChanged={() => void reload()}
                  onNewRequest={() => {
                    setNewRequest(true);
                  }}
                />
              )}
            </Show>
            <Show when={!existing() && !requestBlocks() && outOfStock()}>
              <FreeVpsWaitlist />
            </Show>
            <Show
              when={existing()}
              fallback={
                <Show when={showForm() && !outOfStock()}>
                  <Panel title={copy().stepServer}>
                    <div class="kd-stack">
                      <ServerLocation plan="free" hostId={hostId()} onChange={setHostId} name="free-host" />
                      <Select
                        id="free-distro"
                        label={misc().freeVpsOs}
                        value={distro()}
                        onChange={setDistro}
                        options={distributions.map((item) => ({ value: item.name, text: withCodename(item.name) }))}
                      />
                      <OsHeavyNotice distro={distro()} ramMb={FREE_VPS_RAM_MB} />
                      <TextArea id="free-ssh" label={misc().freeVpsSshKey} helper={misc().freeVpsSshKeyHelp} rows={2} value={sshKey()} onValue={setSshKey} />
                      <Checkbox id="free-accept-use" label={copy().acceptUse} checked={acceptUse()} onChange={setAcceptUse} />
                      <Show when={error()}>{(message) => <InlineNotification kind="error" lowContrast hideCloseButton title={message()} />}</Show>
                      <p class="kd-muted">{copy().reviewTime}</p>
                      <div>
                        <Button icon={Gift16} disabled={submitting() || !acceptUse()} onClick={() => void submit()}>
                          {submitting() ? copy().sendingRequest : copy().sendRequest}
                        </Button>
                      </div>
                    </div>
                  </Panel>
                </Show>
              }
            >
              {(current) => (
                // The request card already opens this VPS; servers without a request need their own button.
                <Show when={request()?.instanceId !== current().id}>
                  <div>
                    <Button
                      href={`/dashboard/instances/${current().id}`}
                      onClick={(event) => {
                        if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey || event.button !== 0) return;
                        event.preventDefault();
                        navigate(`/dashboard/instances/${encodeURIComponent(String(current().id))}`);
                      }}
                      icon={ChevronRight16}
                    >
                      {copy().openVps}
                    </Button>
                  </div>
                </Show>
              )}
            </Show>
          </Show>
        </div>
        <aside class="kd-stack">
          <Panel title={misc().freeVpsWhatYouGet}>
            <ul class="kd-free-vps__list">
              <For each={[FREE_VPS.vcpu, FREE_VPS.ram, misc().freeVpsDisk, misc().freeVpsTraffic, misc().freeVpsPort, misc().freeVpsVirt, misc().freeVpsNoSnapshots]}>
                {(line) => <li>{line}</li>}
              </For>
            </ul>
          </Panel>
          <Panel title={misc().freeVpsHowFree}>
            <ul class="kd-free-vps__list">
              <li>{misc().freeVpsRule1}</li>
              <li>{misc().freeVpsRule2}</li>
              <li>{misc().freeVpsRule3}</li>
              <li>{misc().freeVpsRule4}</li>
            </ul>
          </Panel>
        </aside>
      </div>
    </>
  );
}
