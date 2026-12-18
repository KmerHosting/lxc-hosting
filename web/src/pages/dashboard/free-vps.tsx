import { For, Show, createMemo, createSignal, onCleanup } from "solid-js";
import { useNavigate } from "@solidjs/router";
import { Button, Checkbox, InlineNotification, ProgressIndicator, Select, TextArea, TextInput } from "@/components/ui/carbon";
import { PageHeader, Panel } from "@/components/dashboard/ui";
import { distributions, FREE_VPS, FREE_VPS_RAM_MB, withCodename } from "@/data/plans";
import { ServerLocation } from "@/components/ServerLocation";
import { FreeVpsRequestPanel, useFreeVpsRequest } from "@/components/FreeVpsRequest";
import { OsHeavyNotice } from "@/components/OsHeavyNotice";
import { currentHostsCopy, fillHosts } from "@/lxc-hosts-i18n";
import { currentMiscCopy } from "@/lxc-misc-i18n";
import { locale } from "@/locale";
import { shareNetworks } from "@/lib/share-networks";
import { SHARE_LOCALES, SHARE_LOCALE_NAMES, pickShareLocale, shareText, shareUrl } from "@/lib/share-locale";
import ChevronLeft16 from "@carbon/icons/es/chevron--left/16";
import ChevronRight16 from "@carbon/icons/es/chevron--right/16";
import Copy16 from "@carbon/icons/es/copy/16";
import Gift16 from "@carbon/icons/es/gift/16";
import Share16 from "@carbon/icons/es/share/16";
import TrashCan16 from "@carbon/icons/es/trash-can/16";
import Upload16 from "@carbon/icons/es/upload/16";

// Free VPS: one small server per account, free while the customer renews it each month.
// The customer shares the links in three different places, uploads a screenshot of each, picks a country and sends a request (POST /api/free-vps/requests).
// The team reviews it; approval creates the server.
const MAX_SHOT = 5 * 1024 * 1024;
const SHOT_TYPES = ["image/png", "image/jpeg", "image/webp"];
type InstanceRow = { id: string; hostname: string; planCode: string; status: string };

const SHOTS = [0, 1, 2] as const;

// ISO 3166 alpha-2 codes offered in the country field.
const COUNTRY_CODES =
  "AF AX AL DZ AS AD AO AI AQ AG AR AM AW AU AT AZ BS BH BD BB BY BE BZ BJ BM BT BO BQ BA BW BV BR IO BN BG BF BI CV KH CM CA KY CF TD CL CN CX CC CO KM CG CD CK CR CI HR CU CW CY CZ DK DJ DM DO EC EG SV GQ ER EE SZ ET FK FO FJ FI FR GF PF TF GA GM GE DE GH GI GR GL GD GP GU GT GG GN GW GY HT HM VA HN HK HU IS IN ID IR IQ IE IM IL IT JM JP JE JO KZ KE KI KP KR KW KG LA LV LB LS LR LY LI LT LU MO MG MW MY MV ML MT MH MQ MR MU YT MX FM MD MC MN ME MS MA MZ MM NA NR NP NL NC NZ NI NE NG NU NF MK MP NO OM PK PW PS PA PG PY PE PH PN PL PT PR QA RE RO RU RW BL SH KN LC MF PM VC WS SM ST SA SN RS SC SL SG SX SK SI SB SO ZA GS SS ES LK SD SR SJ SE CH SY TW TJ TZ TH TL TG TK TO TT TN TR TM TC TV UG UA AE GB US UM UY UZ VU VE VN VG VI WF EH YE ZM ZW".split(" ");

function regionName(code: string, lang: string) {
  try {
    return new Intl.DisplayNames([lang], { type: "region" }).of(code) || code;
  } catch {
    return code;
  }
}

// The country the browser suggests: the region of the browser language, if there is one.
function guessCountry(): string {
  try {
    for (const tag of navigator.languages?.length ? navigator.languages : [navigator.language]) {
      const region = new Intl.Locale(tag).region;
      if (region && COUNTRY_CODES.includes(region)) return region;
    }
  } catch {
    // No guess: the customer chooses.
  }
  return "";
}

const ERROR_KEYS: Record<string, "errUsed" | "errPending" | "errRate" | "errClosed" | "errScreenshot" | "errScreenshotsIdentical" | "errHost" | "countryRequired"> = {
  free_vps_already_used: "errUsed",
  free_vps_request_pending: "errPending",
  free_vps_rate_limited: "errRate",
  free_vps_closed: "errClosed",
  screenshot_invalid: "errScreenshot",
  screenshots_identical: "errScreenshotsIdentical",
  host_unavailable: "errHost",
  country_required: "countryRequired",
  country_invalid: "countryRequired",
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
  const [hostname, setHostname] = createSignal(shortName());
  const [sshKey, setSshKey] = createSignal("");
  const [accepted, setAccepted] = createSignal(false);
  const [hostId, setHostId] = createSignal<string | undefined>(undefined);
  const [step, setStep] = createSignal(0);
  const [note, setNote] = createSignal("");
  const [heardFrom, setHeardFrom] = createSignal("");
  // One screenshot per share: three different shares are required.
  const [files, setFiles] = createSignal<(File | null)[]>([null, null, null]);
  const [previews, setPreviews] = createSignal<(string | null)[]>([null, null, null]);
  const [country, setCountry] = createSignal(guessCountry());
  const [fileError, setFileError] = createSignal<string | null>(null);
  const [copied, setCopied] = createSignal<string | null>(null);
  const [confirmed, setConfirmed] = createSignal(false);
  const [existing, setExisting] = createSignal<InstanceRow | null>(null);
  const [loading, setLoading] = createSignal(true);
  const [submitting, setSubmitting] = createSignal(false);
  const [closed, setClosed] = createSignal(false);
  const [newRequest, setNewRequest] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  const fileInputs: (HTMLInputElement | undefined)[] = [];
  // Share language: picked from the known country (server, then form, then browser), unless the customer switches it.
  const [shareLocaleChoice, setShareLocaleChoice] = createSignal<string | null>(null);
  const suggestedShare = createMemo(() =>
    pickShareLocale({
      serverCountry: shareCountry(),
      formCountry: country(),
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
    for (const url of previews()) if (url) URL.revokeObjectURL(url);
  });

  const hostnameValid = () => /^[a-z0-9][a-z0-9-]{1,47}$/.test(hostname());
  const outOfStock = () => FREE_VPS.outOfStock || closed();
  // A pending or approved request blocks a new one; a rejected one allows it.
  const requestBlocks = () => {
    const current = request();
    return Boolean(current && (current.status === "pending" || current.status === "approved"));
  };
  const showForm = () => !existing() && !requestBlocks() && (!request() || newRequest());

  function setAt<T>(list: T[], index: number, value: T) {
    return list.map((item, i) => (i === index ? value : item));
  }

  function pickFile(index: number, next: File | null | undefined) {
    if (!next) return;
    if (!SHOT_TYPES.includes(next.type)) return setFileError(copy().screenshotType);
    if (next.size > MAX_SHOT) return setFileError(copy().screenshotSize);
    const old = previews()[index];
    if (old) URL.revokeObjectURL(old);
    setFileError(null);
    setFiles((list) => setAt(list, index, next));
    setPreviews((list) => setAt(list, index, URL.createObjectURL(next)));
  }

  function clearFile(index: number) {
    const old = previews()[index];
    if (old) URL.revokeObjectURL(old);
    setFiles((list) => setAt(list, index, null));
    setPreviews((list) => setAt(list, index, null));
    const input = fileInputs[index];
    if (input) input.value = "";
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

  // Networks people use where the customer is (WeChat, QQ and Weibo in China, VK in Russia…).
  const networks = () => shareNetworks(locale());
  const networkNames = () => networks().map((item) => item.name).join(", ");
  const allFiles = () => files().every(Boolean);
  const countryOptions = () => {
    const lang = locale();
    const names = COUNTRY_CODES.map((code) => ({ value: code, text: regionName(code, lang) })).sort((a, b) => a.text.localeCompare(b.text, lang));
    return [{ value: "", text: copy().countryChoose }, ...names];
  };
  const canShare = () => typeof navigator !== "undefined" && typeof navigator.share === "function";

  async function submit() {
    const shots = files();
    if (!shots[0] || !shots[1] || !shots[2] || !country()) return;
    setSubmitting(true);
    setError(null);
    const form = new FormData();
    form.set("hostId", hostId() ?? "");
    form.set("distribution", distro());
    form.set("hostname", hostname());
    if (sshKey().trim()) form.set("sshPublicKey", sshKey().trim());
    if (note().trim()) form.set("shareNote", note().trim());
    if (heardFrom().trim()) form.set("heardFrom", heardFrom().trim().slice(0, 300));
    form.set("confirm", "true");
    form.set("screenshot", shots[0], shots[0].name);
    form.set("screenshot2", shots[1], shots[1].name);
    form.set("shareUrl", SHARE_URL_L());
    form.set("screenshot3", shots[2], shots[2].name);
    form.set("country", country());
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
    clearFile(0);
    clearFile(1);
    clearFile(2);
    await reload();
  }

  const stepNames = () => [copy().stepServer, copy().serverLocation, copy().stepShare];
  const stepOneOk = () => accepted() && hostnameValid() && Boolean(distro());

  return (
    <>
      <PageHeader
        title="Free VPS"
        lead={misc().freeVpsLead}
      />
      <div class="kd-split kd-free-vps">
        <div class="kd-stack">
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
              title={misc().freeVpsOutOfStock}
              subtitle={copy().errClosed}
            />
          </Show>
          <Show
            when={existing()}
            fallback={
              <Show when={loaded() && showForm()}>
                <ProgressIndicator class="kd-steps" steps={stepNames()} current={step()} spaceEqually />
                <Show when={step() === 0}>
                  <Panel title={copy().stepServer}>
                    <div class="kd-stack">
                      <Select
                        id="free-distro"
                        label={misc().freeVpsOs}
                        value={distro()}
                        onChange={setDistro}
                        options={distributions.map((item) => ({ value: item.name, text: withCodename(item.name) }))}
                      />
                      <OsHeavyNotice distro={distro()} ramMb={FREE_VPS_RAM_MB} />
                      <TextInput
                        id="free-hostname"
                        label={misc().freeVpsServerName}
                        value={hostname()}
                        onValue={(value) => setHostname(value.toLowerCase())}
                        invalid={!hostnameValid()}
                        invalidText={misc().freeVpsServerNameInvalid}
                      />
                      <TextArea
                        id="free-ssh"
                        label={misc().freeVpsSshKey}
                        helper={misc().freeVpsSshKeyHelp}
                        rows={3}
                        value={sshKey()}
                        onValue={setSshKey}
                      />
                      <Checkbox
                        id="free-rules"
                        label={misc().freeVpsRules}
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
                      <p>{fillHosts(copy().shareIntro, { networks: networkNames() })}</p>
                      <Select
                        id="free-share-language"
                        label={copy().shareLanguage}
                        value={shareLocale()}
                        options={SHARE_LOCALES.map((l) => ({ value: l, text: SHARE_LOCALE_NAMES[l] ?? l }))}
                        onChange={(value: string) => setShareLocaleChoice(value)}
                      />
                      <TextArea id="free-share-text" label={copy().shareMessage} value={SHARE_TEXT_L()} onValue={() => undefined} readOnly />
                      <TextInput id="free-share-link" label={copy().shareLink} value={SHARE_URL_L()} onValue={() => undefined} readOnly />
                      <div class="kd-share-actions">
                        <Button kind="tertiary" size="md" icon={Copy16} onClick={() => void copyText("link", SHARE_URL_L())}>
                          {copied() === "link" ? copy().copied : copy().copy}
                        </Button>
                        <For each={networks()}>
                          {(item) => (
                            <Show
                              when={item.href}
                              fallback={
                                <Button kind="tertiary" size="md" onClick={() => void copyText(item.name, `${SHARE_TEXT_L()} ${SHARE_URL_L()}`)}>
                                  {copied() === item.name ? copy().copied : item.name}
                                </Button>
                              }
                            >
                              {(href) => (
                                <Button kind="tertiary" size="md" href={href()(SHARE_URL_L(), SHARE_TEXT_L())} target="_blank" rel="noreferrer noopener">
                                  {item.name}
                                </Button>
                              )}
                            </Show>
                          )}
                        </For>
                        <Show when={canShare()}>
                          <Button
                            kind="tertiary"
                            size="md"
                            icon={Share16}
                            onClick={() => void navigator.share({ title: "KmerHosting", text: SHARE_TEXT_L(), url: SHARE_URL_L() }).catch(() => undefined)}
                          >
                            {copy().shareNative}
                          </Button>
                        </Show>
                      </div>
                      <TextInput
                        id="free-share-note"
                        label={copy().sharedWhere}
                        placeholder={fillHosts(copy().sharedWherePlaceholder, { network: networks()[0]?.name ?? "" })}
                        value={note()}
                        onValue={setNote}
                      />
                      <TextArea
                        id="free-heard-from"
                        label={copy().heardFrom}
                        helper={copy().heardFromHelp}
                        placeholder={copy().heardFromPlaceholder}
                        rows={2}
                        maxLength={300}
                        value={heardFrom()}
                        onValue={setHeardFrom}
                      />
                      <For each={SHOTS}>
                        {(index) => (
                          <div class="kd-stack">
                            <label class="cds--label" for={`free-screenshot-${index + 1}`}>
                              {fillHosts(copy().screenshot, { n: index + 1 })}
                            </label>
                            <Show when={index === 0}>
                              <span class="kd-muted">{copy().screenshotHelp}</span>
                            </Show>
                            <input
                              ref={(el) => (fileInputs[index] = el)}
                              id={`free-screenshot-${index + 1}`}
                              type="file"
                              accept="image/png,image/jpeg,image/webp"
                              hidden
                              onChange={(event) => pickFile(index, event.currentTarget.files?.[0])}
                            />
                            <Show when={previews()[index]}>
                              {(src) => <img class="kd-share-preview" src={src()} alt={copy().screenshotPreview} />}
                            </Show>
                            <div class="kd-share-actions">
                              <Button kind="tertiary" size="md" icon={Upload16} onClick={() => fileInputs[index]?.click()}>
                                {files()[index] ? copy().screenshotChange : copy().screenshotChoose}
                              </Button>
                              <Show when={files()[index]}>
                                <Button kind="ghost" size="md" icon={TrashCan16} onClick={() => clearFile(index)}>
                                  {copy().screenshotRemove}
                                </Button>
                              </Show>
                            </div>
                          </div>
                        )}
                      </For>
                      <div class="kd-stack">
                        <Show when={fileError()}>{(message) => <InlineNotification kind="error" lowContrast hideCloseButton title={message()} />}</Show>
                      </div>
                      <Select id="free-country" label={copy().country} helper={copy().countryHelp} value={country()} onChange={setCountry} options={countryOptions()} />
                      <p class="kd-muted">{copy().proofNotice}</p>
                      <Checkbox id="free-share-confirm" label={copy().shareConfirm} checked={confirmed()} onChange={setConfirmed} />
                      <Show when={error()}>{(message) => <InlineNotification kind="error" lowContrast hideCloseButton title={message()} />}</Show>
                      <p class="kd-muted">{copy().reviewTime}</p>
                      <div class="kd-share-actions">
                        <Button kind="secondary" icon={ChevronLeft16} disabled={submitting()} onClick={() => setStep(1)}>
                          {copy().back}
                        </Button>
                        <Button icon={Gift16} disabled={outOfStock() || submitting() || !allFiles() || !country() || !confirmed() || !hostnameValid()} onClick={() => void submit()}>
                          {outOfStock() ? misc().freeVpsOutOfStock : submitting() ? copy().sendingRequest : copy().sendRequest}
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
