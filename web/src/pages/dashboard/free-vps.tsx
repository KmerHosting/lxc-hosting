import { For, Show, createSignal, onCleanup } from "solid-js";
import { useNavigate } from "@solidjs/router";
import { Button, Checkbox, InlineNotification, ProgressIndicator, Select, TextArea, TextInput } from "@/components/ui/carbon";
import { PageHeader, Panel } from "@/components/dashboard/ui";
import { distributions, FREE_VPS } from "@/data/plans";
import { ServerLocation } from "@/components/ServerLocation";
import { FreeVpsRequestPanel, useFreeVpsRequest } from "@/components/FreeVpsRequest";
import { currentHostsCopy } from "@/lxc-hosts-i18n";
import ChevronLeft16 from "@carbon/icons/es/chevron--left/16";
import ChevronRight16 from "@carbon/icons/es/chevron--right/16";
import Copy16 from "@carbon/icons/es/copy/16";
import Gift16 from "@carbon/icons/es/gift/16";
import Share16 from "@carbon/icons/es/share/16";
import TrashCan16 from "@carbon/icons/es/trash-can/16";
import Upload16 from "@carbon/icons/es/upload/16";

// Free VPS: one small server per account, free while the customer renews it each month.
// The customer shares the link, uploads a screenshot and sends a request (POST /api/free-vps/requests).
// The team reviews it; approval creates the server.
const SHARE_URL = "https://kmerhosting.com/services/free-vps";
const MAX_SHOT = 5 * 1024 * 1024;
const SHOT_TYPES = ["image/png", "image/jpeg", "image/webp"];
type InstanceRow = { id: string; hostname: string; planCode: string; status: string };

const ERROR_KEYS: Record<string, "errUsed" | "errPending" | "errRate" | "errClosed" | "errScreenshot" | "errHost"> = {
  free_vps_already_used: "errUsed",
  free_vps_request_pending: "errPending",
  free_vps_rate_limited: "errRate",
  free_vps_closed: "errClosed",
  screenshot_invalid: "errScreenshot",
  host_unavailable: "errHost",
};

function shortName() {
  return `free-${crypto.randomUUID().replace(/-/g, "").slice(0, 6)}`;
}

export default function FreeVps() {
  const navigate = useNavigate();
  const copy = () => currentHostsCopy();
  const { request, loaded, reload } = useFreeVpsRequest();
  const [distro, setDistro] = createSignal(distributions.find((item) => item.name === "Ubuntu 24.04 LTS")?.name || distributions[0]?.name || "");
  const [hostname, setHostname] = createSignal(shortName());
  const [sshKey, setSshKey] = createSignal("");
  const [accepted, setAccepted] = createSignal(false);
  const [hostId, setHostId] = createSignal<string | undefined>(undefined);
  const [step, setStep] = createSignal(0);
  const [note, setNote] = createSignal("");
  const [file, setFile] = createSignal<File | null>(null);
  const [preview, setPreview] = createSignal<string | null>(null);
  const [fileError, setFileError] = createSignal<string | null>(null);
  const [copied, setCopied] = createSignal(false);
  const [confirmed, setConfirmed] = createSignal(false);
  const [existing, setExisting] = createSignal<InstanceRow | null>(null);
  const [loading, setLoading] = createSignal(true);
  const [submitting, setSubmitting] = createSignal(false);
  const [closed, setClosed] = createSignal(false);
  const [newRequest, setNewRequest] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  let fileInput: HTMLInputElement | undefined;

  fetch("/api/instances")
    .then((response) => (response.ok ? response.json() : { instances: [] }))
    .then((payload: { instances?: InstanceRow[] }) => {
      setExisting((payload.instances || []).find((item) => item.planCode === "free") || null);
    })
    .catch(() => undefined)
    .finally(() => setLoading(false));

  onCleanup(() => {
    const url = preview();
    if (url) URL.revokeObjectURL(url);
  });

  const hostnameValid = () => /^[a-z0-9][a-z0-9-]{1,47}$/.test(hostname());
  const outOfStock = () => FREE_VPS.outOfStock || closed();
  // A pending or approved request blocks a new one; a rejected one allows it.
  const requestBlocks = () => {
    const current = request();
    return Boolean(current && (current.status === "pending" || current.status === "approved"));
  };
  const showForm = () => !existing() && !requestBlocks() && (!request() || newRequest());

  function pickFile(next: File | null | undefined) {
    if (!next) return;
    if (!SHOT_TYPES.includes(next.type)) return setFileError(copy().screenshotType);
    if (next.size > MAX_SHOT) return setFileError(copy().screenshotSize);
    const old = preview();
    if (old) URL.revokeObjectURL(old);
    setFileError(null);
    setFile(next);
    setPreview(URL.createObjectURL(next));
  }

  function clearFile() {
    const old = preview();
    if (old) URL.revokeObjectURL(old);
    setFile(null);
    setPreview(null);
    if (fileInput) fileInput.value = "";
  }

  async function copyLink() {
    try {
      await navigator.clipboard.writeText(SHARE_URL);
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } catch {
      // Clipboard blocked: the link stays selectable in the field.
    }
  }

  const text = () => encodeURIComponent(copy().shareText);
  const url = encodeURIComponent(SHARE_URL);
  const shortcuts = () => [
    { name: "WhatsApp", href: `https://wa.me/?text=${text()}%20${url}` },
    { name: "Telegram", href: `https://t.me/share/url?url=${url}&text=${text()}` },
    { name: "X", href: `https://twitter.com/intent/tweet?text=${text()}&url=${url}` },
    { name: "Facebook", href: `https://www.facebook.com/sharer/sharer.php?u=${url}` },
  ];
  const canShare = () => typeof navigator !== "undefined" && typeof navigator.share === "function";

  async function submit() {
    const shot = file();
    if (!shot) return;
    setSubmitting(true);
    setError(null);
    const form = new FormData();
    form.set("hostId", hostId() ?? "");
    form.set("distribution", distro());
    form.set("hostname", hostname());
    if (sshKey().trim()) form.set("sshPublicKey", sshKey().trim());
    if (note().trim()) form.set("shareNote", note().trim());
    form.set("confirm", "true");
    form.set("screenshot", shot, shot.name);
    const response = await fetch("/api/free-vps/requests", { method: "POST", body: form }).catch(() => null);
    const payload = response ? await response.json().catch(() => ({})) : {};
    if (response?.status === 401) {
      window.location.href = "/login";
      return;
    }
    setSubmitting(false);
    if (!response?.ok) {
      const code = String(payload.code ?? "");
      if (code === "free_vps_closed") setClosed(true);
      const key = ERROR_KEYS[code];
      setError(key ? copy()[key] : copy().errGeneric);
      if (code === "free_vps_request_pending" || code === "free_vps_already_used") await reload();
      return;
    }
    setNewRequest(false);
    setStep(0);
    clearFile();
    await reload();
  }

  const stepNames = () => [copy().stepServer, copy().serverLocation, copy().stepShare];
  const stepOneOk = () => accepted() && hostnameValid() && Boolean(distro());

  return (
    <>
      <PageHeader
        title="Free VPS"
        lead="A small Linux server to learn, test and run small projects. Free while you use it: renew it for free once a month from this dashboard."
      />
      <div class="kd-split kd-free-vps">
        <div class="kd-stack">
          <Show when={existing()}>
            {(current) => (
              <InlineNotification
                kind="info"
                lowContrast
                hideCloseButton
                title="You already have a Free VPS"
                subtitle={`${current().hostname} is your free server. One Free VPS per account at a time.`}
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
                  setStep(0);
                }}
              />
            )}
          </Show>
          <Show when={!existing() && outOfStock()}>
            <InlineNotification
              kind="warning"
              lowContrast
              hideCloseButton
              title="Out of stock"
              subtitle="All Free VPS places are taken right now. Check back later, or pick a paid plan from $1/month."
            />
          </Show>
          <Show
            when={existing()}
            fallback={
              <Show when={loaded() && showForm()}>
                <ProgressIndicator steps={stepNames()} current={step()} />
                <Show when={step() === 0}>
                  <Panel title={copy().stepServer}>
                    <div class="kd-stack">
                      <Select
                        id="free-distro"
                        label="Operating system"
                        value={distro()}
                        onChange={setDistro}
                        options={distributions.map((item) => ({ value: item.name, text: item.name }))}
                      />
                      <TextInput
                        id="free-hostname"
                        label="Server name"
                        value={hostname()}
                        onValue={(value) => setHostname(value.toLowerCase())}
                        invalid={!hostnameValid()}
                        invalidText="Lowercase letters, digits and hyphens, 2 to 48 characters."
                      />
                      <TextArea
                        id="free-ssh"
                        label="SSH public key (optional)"
                        helper="Without a key, a root password is shown on the server page once it is ready."
                        rows={3}
                        value={sshKey()}
                        onValue={setSshKey}
                      />
                      <Checkbox
                        id="free-rules"
                        label="I will not use this server for mining, spam, attacks, phishing or anything illegal. Abuse ends the server without notice."
                        checked={accepted()}
                        onChange={setAccepted}
                      />
                      <div>
                        <Button icon={ChevronRight16} disabled={loading() || !stepOneOk()} onClick={() => setStep(1)}>
                          {`${copy().next}: ${copy().serverLocation}`}
                        </Button>
                      </div>
                    </div>
                  </Panel>
                </Show>
                <Show when={step() === 1}>
                  <Panel title={copy().serverLocation}>
                    <div class="kd-stack">
                      <ServerLocation plan="free" hostId={hostId()} onChange={setHostId} name="free-host" />
                      <div class="kd-share-actions">
                        <Button kind="secondary" icon={ChevronLeft16} onClick={() => setStep(0)}>
                          {copy().back}
                        </Button>
                        <Button icon={ChevronRight16} onClick={() => setStep(2)}>
                          {`${copy().next}: ${copy().stepShare}`}
                        </Button>
                      </div>
                    </div>
                  </Panel>
                </Show>
                <Show when={step() === 2}>
                  <Panel title={copy().stepShare}>
                    <div class="kd-stack">
                      <p>{copy().shareIntro}</p>
                      <TextInput id="free-share-link" label={copy().shareLink} value={SHARE_URL} onValue={() => undefined} readOnly />
                      <div class="kd-share-actions">
                        <Button kind="tertiary" size="md" icon={Copy16} onClick={() => void copyLink()}>
                          {copied() ? copy().copied : copy().copy}
                        </Button>
                        <For each={shortcuts()}>
                          {(item) => (
                            <Button kind="tertiary" size="md" href={item.href} target="_blank" rel="noreferrer noopener">
                              {item.name}
                            </Button>
                          )}
                        </For>
                        <Show when={canShare()}>
                          <Button
                            kind="tertiary"
                            size="md"
                            icon={Share16}
                            onClick={() => void navigator.share({ title: "Free VPS", text: copy().shareText, url: SHARE_URL }).catch(() => undefined)}
                          >
                            {copy().shareNative}
                          </Button>
                        </Show>
                      </div>
                      <TextInput
                        id="free-share-note"
                        label={copy().sharedWhere}
                        placeholder={copy().sharedWherePlaceholder}
                        value={note()}
                        onValue={setNote}
                      />
                      <div class="kd-stack">
                        <label class="cds--label" for="free-screenshot">
                          {copy().screenshot}
                        </label>
                        <span class="kd-muted">{copy().screenshotHelp}</span>
                        <input
                          ref={fileInput}
                          id="free-screenshot"
                          type="file"
                          accept="image/png,image/jpeg,image/webp"
                          hidden
                          onChange={(event) => pickFile(event.currentTarget.files?.[0])}
                        />
                        <Show when={preview()}>
                          {(src) => <img class="kd-share-preview" src={src()} alt={copy().screenshotPreview} />}
                        </Show>
                        <div class="kd-share-actions">
                          <Button kind="tertiary" size="md" icon={Upload16} onClick={() => fileInput?.click()}>
                            {file() ? copy().screenshotChange : copy().screenshotChoose}
                          </Button>
                          <Show when={file()}>
                            <Button kind="ghost" size="md" icon={TrashCan16} onClick={clearFile}>
                              {copy().screenshotRemove}
                            </Button>
                          </Show>
                        </div>
                        <Show when={fileError()}>{(message) => <InlineNotification kind="error" lowContrast hideCloseButton title={message()} />}</Show>
                      </div>
                      <Checkbox id="free-share-confirm" label={copy().shareConfirm} checked={confirmed()} onChange={setConfirmed} />
                      <Show when={error()}>{(message) => <InlineNotification kind="error" lowContrast hideCloseButton title={message()} />}</Show>
                      <div class="kd-share-actions">
                        <Button kind="secondary" icon={ChevronLeft16} disabled={submitting()} onClick={() => setStep(1)}>
                          {copy().back}
                        </Button>
                        <Button icon={Gift16} disabled={outOfStock() || submitting() || !file() || !confirmed() || !hostnameValid()} onClick={() => void submit()}>
                          {outOfStock() ? "Out of stock" : submitting() ? copy().sendingRequest : copy().sendRequest}
                        </Button>
                      </div>
                    </div>
                  </Panel>
                </Show>
              </Show>
            }
          >
            {(current) => (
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
                  Open {current().hostname}
                </Button>
              </div>
            )}
          </Show>
        </div>
        <aside class="kd-stack">
          <Panel title="What you get">
            <ul class="kd-free-vps__list">
              <For each={[FREE_VPS.vcpu, FREE_VPS.ram, FREE_VPS.ssd, FREE_VPS.traffic, FREE_VPS.port, "LXC virtualization, root access", FREE_VPS.snapshots]}>
                {(line) => <li>{line}</li>}
              </For>
            </ul>
          </Panel>
          <Panel title="How it stays free">
            <ul class="kd-free-vps__list">
              <li>$0, no credit or card needed.</li>
              <li>In the last {FREE_VPS.renewWindowDays} days of each month, click "Renew for free" on the server page. We send a reminder 3 days before.</li>
              <li>Not renewed: the server stops, and is deleted with its data {FREE_VPS.keepStoppedDays} days later unless you renew it.</li>
              <li>One Free VPS per account. Need more? Any paid plan starts at $1/month.</li>
            </ul>
          </Panel>
        </aside>
      </div>
    </>
  );
}
