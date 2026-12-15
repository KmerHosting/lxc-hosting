import { For, Show, createSignal } from "solid-js";
import { Button, CodeSnippet, ContentSwitcher, TextInput } from "@/components/ui/carbon";
import { Icon } from "@/components/ui/icon";
import { interpolateApps, type LxcAppsCopy } from "@/lxc-apps-i18n";
import CheckmarkFilled16 from "@carbon/icons/es/checkmark--filled/16";
import Renew16 from "@carbon/icons/es/renew/16";
import WarningFilled16 from "@carbon/icons/es/warning--filled/16";

// Free KmerHosting subdomain or the customer's own domain, with the DNS check an own domain must
// pass first. Shared by the Web domains panel, the "Install an open-source app" dialog, the
// "Change address" dialog and the deploy page. The server checks the DNS again on every create.

export type DnsCheck = { domain: string; expected: string; addresses: string[]; points: boolean };

/** What the customer typed, compared with the text that was checked (the server normalizes). */
export function domainInputKey(value: string) {
  return value.trim().toLowerCase().replace(/\.$/, "");
}

/**
 * DNS check against `endpoint` (POST { domain } -> { check }). `verified(domain)` is true only for
 * the exact text that passed, so editing the domain asks for a new check.
 */
export function dnsCheck(endpoint: string) {
  const [check, setCheck] = createSignal<DnsCheck | null>(null);
  const [checkedKey, setCheckedKey] = createSignal("");
  const [error, setError] = createSignal<string | null>(null);
  const [checking, setChecking] = createSignal(false);

  const run = async (domain: string) => {
    const key = domainInputKey(domain);
    if (!key) return;
    setChecking(true);
    setError(null);
    try {
      const response = await fetch(endpoint, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ domain: key }),
      });
      const result = await response.json().catch(() => ({}));
      if (!response.ok) throw new Error(result.error || "DNS check failed");
      setCheck(result.check as DnsCheck);
      setCheckedKey(key);
    } catch (err) {
      setCheck(null);
      setCheckedKey(key);
      setError(err instanceof Error ? err.message : "DNS check failed");
    } finally {
      setChecking(false);
    }
  };

  const reset = () => {
    setCheck(null);
    setCheckedKey("");
    setError(null);
  };

  const verified = (domain: string) => Boolean(check()?.points && checkedKey() && checkedKey() === domainInputKey(domain));
  const resultFor = (domain: string) => (checkedKey() && checkedKey() === domainInputKey(domain) ? { check: check(), error: error() } : { check: null, error: null });

  return { run, reset, verified, resultFor, checking };
}

export type DnsCheckState = ReturnType<typeof dnsCheck>;

/** The A record to create, in 3 steps. `ip` is the public IPv4 of the server (or host). */
export function OwnDomainSteps(props: { copy: LxcAppsCopy; ip: string; lastStep: string }) {
  return (
    <div class="kd-domain-steps">
      <p class="kd-domain-steps__title">{props.copy.ownStepsTitle}</p>
      <ol>
        <li>
          {props.copy.ownStep1}
          <dl class="kd-domain-steps__record">
            <dt>{props.copy.recordType}</dt>
            <dd>
              <code>A</code>
            </dd>
            <dt>{props.copy.recordName}</dt>
            <dd>{props.copy.recordNameValue}</dd>
            <dt>{props.copy.recordValue}</dt>
            <dd>
              <Show when={props.ip} fallback={<span>-</span>}>
                <CodeSnippet type="inline" feedback={props.copy.copied} code={props.ip} />
              </Show>
            </dd>
          </dl>
          <span class="kd-domain-steps__note">{props.copy.cloudflareNote}</span>
        </li>
        <li>{props.copy.ownStep2}</li>
        <li>{props.lastStep}</li>
      </ol>
    </div>
  );
}

/** Result of a DNS check: expected IPv4 next to what the domain resolves to. */
export function DnsCheckResult(props: { copy: LxcAppsCopy; check: DnsCheck | null; error: string | null }) {
  return (
    <Show
      when={!props.error}
      fallback={
        <div class="kd-dns-result kd-dns-result--bad">
          <Icon icon={WarningFilled16} />
          <p>{props.error}</p>
        </div>
      }
    >
      <Show when={props.check}>
        {(check) => (
          <div class={`kd-dns-result ${check().points ? "kd-dns-result--ok" : "kd-dns-result--bad"}`}>
            <Icon icon={check().points ? CheckmarkFilled16 : WarningFilled16} />
            <div>
              <p class="kd-dns-result__title">{interpolateApps(check().points ? props.copy.dnsOk : props.copy.dnsBad, { domain: check().domain })}</p>
              <dl class="kd-dns-result__table">
                <dt>{props.copy.dnsExpected}</dt>
                <dd>
                  <code>{check().expected}</code>
                </dd>
                <dt>{props.copy.dnsFound}</dt>
                <dd>
                  <Show when={check().addresses.length} fallback={<span>{props.copy.dnsNone}</span>}>
                    <For each={check().addresses}>{(address) => <code class={address === check().expected ? "" : "kd-dns-result__wrong"}>{address}</code>}</For>
                  </Show>
                </dd>
              </dl>
              <Show when={!check().points}>
                <p class="kd-dns-result__help">{props.copy.dnsBadHelp}</p>
              </Show>
            </div>
          </div>
        )}
      </Show>
    </Show>
  );
}

/** Domain field with its "Check DNS" button and result. */
export function DomainDnsField(props: {
  id: string;
  copy: LxcAppsCopy;
  domain: string;
  onDomainChange: (value: string) => void;
  dns: DnsCheckState;
  disabled?: boolean;
  label: string;
}) {
  const result = () => props.dns.resultFor(props.domain);
  const verified = () => props.dns.verified(props.domain);
  const statusId = () => `${props.id}-dns-status`;
  const showHint = () => !verified() && !result().check && !result().error && Boolean(props.domain.trim());
  const run = () => {
    if (props.domain.trim() && !props.dns.checking()) void props.dns.run(props.domain);
  };
  return (
    <div class="kd-dns-field">
      <div class="kd-dns-field__row">
        <TextInput
          id={props.id}
          label={props.label}
          value={props.domain}
          onValue={(value) => props.onDomainChange(value.toLowerCase())}
          onKeyDown={(event) => {
            if (event.key === "Enter") {
              event.preventDefault();
              run();
            }
          }}
          placeholder="app.example.com"
          maxLength={253}
          disabled={props.disabled}
          autocomplete="off"
          autocapitalize="none"
          spellcheck={false}
          inputMode="url"
          aria-describedby={statusId()}
          aria-invalid={Boolean(result().error || (result().check && !result().check!.points)) || undefined}
        />
        <Button kind={verified() ? "ghost" : "tertiary"} size="md" icon={Renew16} disabled={props.disabled || props.dns.checking() || !props.domain.trim()} onClick={run}>
          {props.dns.checking() ? props.copy.checkingDns : props.copy.checkDns}
        </Button>
      </div>
      {/* Always rendered, so screen readers announce the result when it arrives. */}
      <div id={statusId()} class="kd-dns-field__status" role="status" aria-live="polite">
        <DnsCheckResult copy={props.copy} check={result().check} error={result().error} />
        <Show when={showHint()}>
          <p class="kd-dns-field__hint">{props.copy.dnsCheckFirst}</p>
        </Show>
      </div>
    </div>
  );
}

/** Free subdomain / own domain switch with the matching help, steps and DNS check. */
export function DomainChoice(props: {
  idPrefix: string;
  copy: LxcAppsCopy;
  own: boolean;
  onOwnChange: (own: boolean) => void;
  domain: string;
  onDomainChange: (value: string) => void;
  dns: DnsCheckState;
  ip: string;
  freeHelp: string;
  ownLastStep: string;
  disabled?: boolean;
}) {
  return (
    <div class="kd-domain-mode">
      <ContentSwitcher
        size="md"
        selected={props.own ? "own" : "free"}
        onChange={(name) => props.onOwnChange(name === "own")}
        label={props.copy.domainModeLabel}
        items={[
          { name: "free", text: props.copy.modeFree, disabled: props.disabled },
          { name: "own", text: props.copy.modeOwn, disabled: props.disabled },
        ]}
      />
      <Show when={props.own} fallback={<p class="kd-domain-mode__help">{props.freeHelp}</p>}>
        <OwnDomainSteps copy={props.copy} ip={props.ip} lastStep={props.ownLastStep} />
        <DomainDnsField
          id={`${props.idPrefix}-domain`}
          copy={props.copy}
          domain={props.domain}
          onDomainChange={props.onDomainChange}
          dns={props.dns}
          disabled={props.disabled}
          label={props.copy.ownDomainLabel}
        />
      </Show>
    </div>
  );
}
