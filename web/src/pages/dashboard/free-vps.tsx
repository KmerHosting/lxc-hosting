import { For, Show, createMemo, createSignal, onCleanup } from "solid-js";
import { useNavigate } from "@solidjs/router";
import { Button, Checkbox, InlineNotification, Select, TextArea } from "@/components/ui/carbon";
import { PageHeader, Panel } from "@/components/dashboard/ui";
import { distributions, FREE_VPS, FREE_VPS_RAM_MB, withCodename } from "@/data/plans";
import { FreeVpsRequestPanel, useFreeVpsRequest } from "@/components/FreeVpsRequest";
import { FreeVpsSkeleton } from "@/components/FreeVpsSkeleton";
import { OsHeavyNotice } from "@/components/OsHeavyNotice";
import { ServerLocation } from "@/components/ServerLocation";
import { currentHostsCopy, fillHosts } from "@/lxc-hosts-i18n";
import { currentMiscCopy } from "@/lxc-misc-i18n";
import { SHARE_LOCALES, SHARE_LOCALE_NAMES, pickShareLocale, shareText, shareUrl } from "@/lib/share-locale";
import { locale as pageLocale } from "@/locale";
import ChevronRight16 from "@carbon/icons/es/chevron--right/16";
import Copy16 from "@carbon/icons/es/copy/16";
import Gift16 from "@carbon/icons/es/gift/16";
import Upload16 from "@carbon/icons/es/upload/16";

// Free VPS: one small server per account, free while the customer renews it each month.
// The customer shares the link in three places, drops the three screenshots at once, picks the OS and sends a request (POST /api/free-vps/requests). The server picks the host.
// The team reviews it; approval creates the server.
const MAX_SHOT = 5 * 1024 * 1024;
const SHOT_TYPES = ["image/png", "image/jpeg", "image/webp"];
type InstanceRow = { id: string; hostname: string; planCode: string; status: string };

type Shot = { file: File; hash: string; url: string };

async function sha256(file: File) {
  const digest = await crypto.subtle.digest("SHA-256", await file.arrayBuffer());
  return Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, "0")).join("");
}

function Close16Icon() {
  return (
    <svg width="16" height="16" viewBox="0 0 32 32" aria-hidden="true" fill="currentColor">
      <path d="M17.4141 16 24 9.4141 22.5859 8 16 14.5859 9.4143 8 8 9.4141 14.5859 16 8 22.5859 9.4143 24 16 17.4141 22.5859 24 24 22.5859 17.4141 16z" />
    </svg>
  );
}

const ERROR_KEYS: Record<string, "errUsed" | "errPending" | "errRate" | "errClosed" | "errScreenshot" | "errScreenshotsIdentical" | "errHost" | "errAcceptUse"> = {
  free_vps_already_used: "errUsed",
  free_vps_request_pending: "errPending",
  free_vps_rate_limited: "errRate",
  free_vps_closed: "errClosed",
  screenshot_invalid: "errScreenshot",
  screenshots_identical: "errScreenshotsIdentical",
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
  const { request, loaded, reload, shareCountry } = useFreeVpsRequest();
  const [distro, setDistro] = createSignal(distributions.find((item) => item.name === "Ubuntu 24.04 LTS")?.name || distributions[0]?.name || "");
  const [sshKey, setSshKey] = createSignal("");
  const [hostId, setHostId] = createSignal<string | undefined>(undefined);
  const [acceptUse, setAcceptUse] = createSignal(false);
  // The three screenshots, picked together in one field. Each keeps its SHA-256 to refuse the same image twice.
  const [shots, setShots] = createSignal<Shot[]>([]);
  const [dragOver, setDragOver] = createSignal(false);
  const [fileError, setFileError] = createSignal<string | null>(null);
  const [copied, setCopied] = createSignal<string | null>(null);
  const [existing, setExisting] = createSignal<InstanceRow | null>(null);
  const [loading, setLoading] = createSignal(true);
  const [submitting, setSubmitting] = createSignal(false);
  const [closed, setClosed] = createSignal(false);
  const [newRequest, setNewRequest] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  let fileInput: HTMLInputElement | undefined;
  // Share language: the language chosen on the site, then the browser's, then the country's, unless the customer switches it.
  const [shareLocaleChoice, setShareLocaleChoice] = createSignal<string | null>(null);
  // Read again when the page language changes. Without a saved choice the browser languages decide.
  const siteLocale = () => {
    const current = pageLocale();
    return /(?:^|; )kh_locale=/.test(document.cookie) ? current : null;
  };
  const suggestedShare = createMemo(() =>
    pickShareLocale({
      siteLocale: siteLocale(),
      serverCountry: shareCountry(),
      languages: typeof navigator !== "undefined" ? (navigator.languages?.length ? navigator.languages : [navigator.language]) : [],
      timeZone: (() => {
        try {
          return Intl.DateTimeFormat().resolvedOptions().timeZone;
        } catch {
          return null;
        }
      })(),
    }),
  );
  const shareLocale = () => shareLocaleChoice() ?? suggestedShare().locale;
  const SHARE_URL_L = () => shareUrl(shareLocale());
  const SHARE_TEXT_L = () => shareText(shareLocale());

  fetch("/api/instances")
    .then((response) => (response.ok ? response.json() : { instances: [] }))
    .then((payload: { instances?: InstanceRow[] }) => {
      setExisting((payload.instances || []).find((item) => item.planCode === "free") || null);
    })
    .catch(() => undefined)
    .finally(() => setLoading(false));

  onCleanup(() => {
    for (const shot of shots()) URL.revokeObjectURL(shot.url);
  });

  // Until both answers are in, the page shows a skeleton of the form. Signed-out visitors get the form too.
  const waiting = () => loading() || !loaded();
  const outOfStock = () => FREE_VPS.outOfStock || closed();
  // A pending or approved request blocks a new one; a rejected one allows it.
  const requestBlocks = () => {
    const current = request();
    return Boolean(current && (current.status === "pending" || current.status === "approved"));
  };
  const showForm = () => !existing() && !requestBlocks() && (!request() || newRequest());

  async function addFiles(list: FileList | null) {
    const picked = Array.from(list ?? []);
    if (!picked.length) return;
    setFileError(null);
    const next = [...shots()];
    for (const file of picked) {
      if (next.length >= 3) {
        setFileError(copy().screenshotsMany);
        break;
      }
      if (!SHOT_TYPES.includes(file.type)) {
        setFileError(copy().screenshotType);
        continue;
      }
      if (file.size > MAX_SHOT) {
        setFileError(copy().screenshotSize);
        continue;
      }
      const hash = await sha256(file);
      if (next.some((shot) => shot.hash === hash)) {
        setFileError(copy().screenshotsSame);
        continue;
      }
      next.push({ file, hash, url: URL.createObjectURL(file) });
    }
    setShots(next);
  }

  function removeShot(index: number) {
    const shot = shots()[index];
    if (shot) URL.revokeObjectURL(shot.url);
    setShots((list) => list.filter((_, i) => i !== index));
    setFileError(null);
  }

  function clearShots() {
    for (const shot of shots()) URL.revokeObjectURL(shot.url);
    setShots([]);
  }

  // Copies the link (or, for a network without a share link, the text and the link).
  async function copyText(key: string, value: string) {
    try {
      await navigator.clipboard.writeText(value);
      setCopied(key);
      setTimeout(() => setCopied((current) => (current === key ? null : current)), 2000);
    } catch {
      // Clipboard blocked: the link stays selectable in the field.
    }
  }

  async function submit() {
    const list = shots();
    if (list.length !== 3) return setFileError(copy().screenshotsFew);
    setSubmitting(true);
    setError(null);
    const form = new FormData();
    form.set("distribution", distro());
    form.set("hostname", shortName());
    if (sshKey().trim()) form.set("sshPublicKey", sshKey().trim());
    if (hostId()) form.set("hostId", hostId()!);
    form.set("acceptUse", acceptUse() ? "yes" : "no");
    form.set("screenshot", list[0].file, list[0].file.name);
    form.set("screenshot2", list[1].file, list[1].file.name);
    form.set("screenshot3", list[2].file, list[2].file.name);
    form.set("shareUrl", SHARE_URL_L());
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
    clearShots();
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
            <Show when={!existing() && outOfStock()}>
              <InlineNotification
                kind="warning"
                lowContrast
                hideCloseButton
                title={misc().freeVpsOutOfStock}
                subtitle={copy().errClosed}
              />
            </Show>
            <Show
              when={existing()}
              fallback={
                <Show when={showForm()}>
                  <Panel title={copy().stepShare}>
                    <div class="kd-stack">
                      <p>{copy().shareIntro}</p>
                      <div class="kd-free-vps__lang">
                        <Select
                          id="free-share-language"
                          label={copy().shareLanguage}
                          value={shareLocale()}
                          options={SHARE_LOCALES.map((l) => ({ value: l, text: SHARE_LOCALE_NAMES[l] ?? l }))}
                          onChange={(value: string) => setShareLocaleChoice(value)}
                        />
                      </div>
                      <TextArea id="free-share-text" label={copy().shareMessage} rows={2} value={`${SHARE_TEXT_L()}\n${SHARE_URL_L()}`} onValue={() => undefined} readOnly />
                      <div>
                        <Button kind="tertiary" size="md" icon={Copy16} onClick={() => void copyText("all", `${SHARE_TEXT_L()}\n${SHARE_URL_L()}`)}>
                          {copied() === "all" ? copy().copied : copy().copy}
                        </Button>
                      </div>
                    </div>
                  </Panel>
                  <Panel title={copy().stepShots}>
                    <div class="kd-stack">
                      <input
                        ref={(el) => (fileInput = el)}
                        id="free-screenshots"
                        type="file"
                        multiple
                        accept="image/png,image/jpeg,image/webp"
                        hidden
                        onChange={(event) => {
                          void addFiles(event.currentTarget.files);
                          event.currentTarget.value = "";
                        }}
                      />
                      <div
                        class="kd-free-vps__drop"
                        classList={{ "is-over": dragOver() }}
                        role="button"
                        tabindex="0"
                        onClick={() => shots().length < 3 && fileInput?.click()}
                        onKeyDown={(event) => (event.key === "Enter" || event.key === " ") && shots().length < 3 && fileInput?.click()}
                        onDragOver={(event) => {
                          event.preventDefault();
                          setDragOver(true);
                        }}
                        onDragLeave={() => setDragOver(false)}
                        onDrop={(event) => {
                          event.preventDefault();
                          setDragOver(false);
                          void addFiles(event.dataTransfer?.files ?? null);
                        }}
                      >
                        <Show when={shots().length > 0} fallback={<span>{copy().screenshotsDrop}</span>}>
                          <div class="kd-free-vps__thumbs">
                            <For each={shots()}>
                              {(shot, index) => (
                                <div class="kd-free-vps__thumb">
                                  <img src={shot.url} alt={copy().screenshotPreview} />
                                  <button
                                    type="button"
                                    aria-label={copy().screenshotRemove}
                                    title={copy().screenshotRemove}
                                    onClick={(event) => {
                                      event.stopPropagation();
                                      removeShot(index());
                                    }}
                                  >
                                    <Close16Icon />
                                  </button>
                                </div>
                              )}
                            </For>
                          </div>
                        </Show>
                      </div>
                      <div class="kd-share-actions">
                        <span class="kd-muted">{fillHosts(copy().screenshotsCount, { n: shots().length })}</span>
                        <Show when={shots().length > 0 && shots().length < 3}>
                          <Button kind="tertiary" size="md" icon={Upload16} onClick={() => fileInput?.click()}>
                            {copy().screenshotsAdd}
                          </Button>
                        </Show>
                      </div>
                      <Show when={fileError()}>{(message) => <InlineNotification kind="error" lowContrast hideCloseButton title={message()} />}</Show>
                      <p class="kd-muted">{copy().proofNotice}</p>
                    </div>
                  </Panel>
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
                        <Button icon={Gift16} disabled={outOfStock() || submitting() || shots().length !== 3 || !acceptUse()} onClick={() => void submit()}>
                          {outOfStock() ? misc().freeVpsOutOfStock : submitting() ? copy().sendingRequest : copy().sendRequest}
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
              <li>{fillHosts(misc().freeVpsRule2, { days: FREE_VPS.renewWindowDays })}</li>
              <li>{misc().freeVpsRule4}</li>
            </ul>
          </Panel>
        </aside>
      </div>
    </>
  );
}
