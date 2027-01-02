// Paid backups of a server, under its snapshots. Nothing is shown while the server answers 404:
// the option is off, or it does not exist for this server (Free VPS).
import { Show, createEffect, createSignal, on, onCleanup, type JSX } from "solid-js";
import Renew16 from "@carbon/icons/es/renew/16";
import Restart16 from "@carbon/icons/es/restart/16";
import { Button, InlineNotification, Modal, TextInput } from "@/components/ui/carbon";
import { signInUrl } from "@/components/BalanceDialog";
import { Panel, SimpleTable, StatusDot, money } from "@/components/dashboard/ui";
import { may } from "@/lib/member-access";
import { portalFetch } from "@/lib/portal-fetch";
import { createPurchase, here } from "@/lib/purchase";
import { takeDraft } from "@/lib/purchase-draft";
import { belongsTo, micros, nextStep } from "@/lib/purchase-resume";
import { repeatWhileVisible } from "@/lib/visible-refresh";
import { locale } from "@/locale";
import { currentInstanceCopy } from "@/lxc-instance-i18n";
import { say, sayServer } from "@/portal-text";

type Backup = { id: string; time: string; bytes: number | null };
type Overview = {
  status: "off" | "active" | "ending";
  blocked: string | null;
  monthlyPrice: number;
  endsAt: string | null;
  purgeAt: string | null;
  lastBackupAt: string | null;
  nextManualAt: string | null;
  backups: Backup[];
  current: { kind: "auto" | "manual" | "restore"; status: "queued" | "running" } | null;
  problem: string | null;
};
type Quote = { monthlyPrice: number; amount: number; nextRenewalBackupAmount: number };

const KIND = "vps-backups";
const utc = (at: string) => `${new Date(at).toLocaleString(locale(), { dateStyle: "medium", timeStyle: "short", timeZone: "UTC" })} UTC`;
const size = (bytes: number | null) => (bytes ? `${Math.max(0.1, bytes / 1024 ** 3).toFixed(1)} GB` : "-");

export function BackupsPanel(props: {
  instanceId: string;
  hostname: string;
  busy: boolean;
  onMessage: (text: string) => void;
  onError: (text: string | null) => void;
  /** The server changed: its amounts, or its state during a restore. */
  onChanged: () => void;
  /** Shows the tab of this panel, when the customer comes back from a top-up. */
  onShow: () => void;
}) {
  const copy = () => currentInstanceCopy();
  const [overview, setOverview] = createSignal<Overview | null>(null);
  const [quote, setQuote] = createSignal<Quote | null>(null);
  // Two pop-ups: 1 the details, 2 the payment. 0: closed.
  const [step, setStep] = createSignal<0 | 1 | 2>(0);
  const [priceChanged, setPriceChanged] = createSignal(false);
  const [pending, setPending] = createSignal<"quote" | "on" | "off" | "run" | "restore" | null>(null);
  const [offOpen, setOffOpen] = createSignal(false);
  const [restoring, setRestoring] = createSignal<Backup | null>(null);
  const [typed, setTyped] = createSignal("");
  const purchase = createPurchase();
  const address = () => `/api/instances/${props.instanceId}/backups`;
  let purchaseKey = "";
  let draftRead = false;

  const load = async () => {
    const response = await portalFetch(address());
    if (response.ok) setOverview((await response.json()).backups);
    else if (response.status === 404) setOverview(null);
    if (response.ok && !draftRead) {
      draftRead = true;
      void resume();
    }
  };
  createEffect(
    on(
      () => props.instanceId,
      () => {
        void load().catch(() => undefined);
        onCleanup(repeatWhileVisible(load, () => (overview()?.current ? 10_000 : 60_000)));
      },
    ),
  );

  /** Sends a request and returns its answer, or null after showing why it was refused. */
  const send = async (step: NonNullable<ReturnType<typeof pending>>, method: string, path: string, body?: object) => {
    setPending(step);
    props.onError(null);
    try {
      const response = await portalFetch(path, {
        method,
        ...(body && { headers: { "content-type": "application/json" }, body: JSON.stringify(body) }),
      });
      if (response.status === 401) {
        window.location.href = signInUrl(here());
        return null;
      }
      const result = await response.json();
      if (response.ok) return result;
      const order = {
        kind: KIND,
        data: { instanceId: props.instanceId },
        amountMicros: micros(Number(quote()?.amount || 0)),
        idempotencyKey: purchaseKey,
        path: `/dashboard/instances/${props.instanceId}`,
      };
      if (step !== "on" || !(await purchase.refused(result, order))) throw new Error(sayServer(result.error) || say("Action failed"));
    } catch (err) {
      props.onError(err instanceof Error ? err.message : say("Action failed"));
    } finally {
      setPending(null);
    }
    return null;
  };
  const changed = async (message: string) => {
    props.onMessage(message);
    props.onChanged();
    await load().catch(() => undefined);
  };

  const review = async (key: string = crypto.randomUUID()) => {
    purchaseKey = key;
    setPriceChanged(false);
    setQuote((await send("quote", "GET", `${address()}/option`))?.quote ?? null);
  };
  const turnOn = async () => {
    const result = await send("on", "POST", `${address()}/option`, { idempotencyKey: purchaseKey });
    setStep(0);
    if (!result) return;
    setQuote(null);
    await changed(result.amount ? say("Backups are on. {{amount}} was paid from your balance.", { amount: money(result.amount) }) : copy().enabled);
  };
  const turnOff = async () => {
    const result = await send("off", "DELETE", `${address()}/option`);
    setOffOpen(false);
    if (result) await changed(say("On until {{date}}", { date: utc(result.endsAt) }));
  };
  const backUp = async () => {
    if (await send("run", "POST", address())) await changed(say("Backup waiting to start"));
  };
  const restore = async () => {
    const result = await send("restore", "PUT", address(), { id: restoring()?.id, hostname: typed() });
    if (!result) return;
    setRestoring(null);
    await changed(say("Restore in progress"));
  };

  /** Back from a top-up: a new quote, then the payment the customer had confirmed, once. */
  const resume = async () => {
    const saved = takeDraft<{ instanceId: string }>(KIND);
    if (!saved || saved.data.instanceId !== props.instanceId) return;
    const accountId = await purchase.ready;
    if (!belongsTo(saved, accountId)) return;
    props.onShow();
    await review(saved.idempotencyKey);
    const offer = quote();
    if (!offer) return;
    const next = nextStep(saved, { accountId, amountMicros: micros(offer.amount), consent: true });
    if (next === "finish") await turnOn();
    else if (next === "changed") {
      setPriceChanged(true);
      setStep(1);
    }
  };

  const waiting = () => props.busy || pending() !== null;
  const current = () => {
    const now = overview()?.current;
    if (!now) return undefined;
    if (now.kind === "restore") return say("Restore in progress");
    return now.status === "queued" ? say("Backup waiting to start") : say("Backup in progress");
  };
  const state = (shown: Overview): JSX.Element => {
    if (current()) return <StatusDot tone="info">{current()}</StatusDot>;
    if (shown.status === "active") return <StatusDot tone="positive">{copy().enabled}</StatusDot>;
    if (shown.status === "ending") return <StatusDot tone="caution">{say("On until {{date}}", { date: utc(shown.endsAt!) })}</StatusDot>;
    return <StatusDot tone="neutral">{copy().disabled}</StatusDot>;
  };

  return (
    <Show when={overview()}>
      {(shown) => (
        <Panel
          title={say("Backups")}
          description={say("One automatic backup every night, kept for 7 days. {{price}} per month, added to each renewal.", { price: money(shown().monthlyPrice) })}
          aside={state(shown())}
        >
          <p class="kd-muted">{say("Files are copied while the server runs. If it has a database, also save a database dump on the server.")}</p>
          <p class="kd-muted">{say("Backups are kept on the same host as the server. Also keep your own copy of important data.")}</p>
          <Show when={shown().problem}>
            {(problem) => <InlineNotification kind="warning" lowContrast hideCloseButton title={sayServer(problem()) || say("Action failed")} />}
          </Show>

          <div class="kd-action-row">
            <div>
              <Show
                when={shown().status !== "off"}
                fallback={
                  <p>
                    {shown().blocked
                      ? sayServer(shown().blocked!)
                      : shown().purgeAt && shown().backups.length
                          ? say("The backups will be deleted on {{date}}.", { date: utc(shown().purgeAt!) })
                        : null}
                  </p>
                }
              >
                <p>
                  {shown().lastBackupAt
                    ? say("Last backup: {{date}}", { date: utc(shown().lastBackupAt!) })
                    : say("The first automatic backup runs between 00:00 and 06:00 UTC.")}
                </p>
                <Show when={shown().nextManualAt}>{(at) => <p class="kd-muted">{say("You can start the next backup from {{date}}.", { date: utc(at()) })}</p>}</Show>
              </Show>
            </div>
            <div class="kd-action-row__controls">
              <Show when={shown().status !== "off" && may("services.manage")}>
                <Button data-kh-track="instance_details.backup_now" kind="tertiary" icon={Renew16} disabled={waiting() || Boolean(shown().current || shown().nextManualAt)} onClick={() => void backUp()}>
                  {pending() === "run" ? copy().working : say("Back up now")}
                </Button>
              </Show>
              <Show when={may("billing.spend")}>
                <Show when={shown().status === "active"}>
                  <Button data-kh-track="instance_details.backups_off" kind="ghost" disabled={waiting()} onClick={() => setOffOpen(true)}>
                    {say("Turn off backups")}
                  </Button>
                </Show>
                <Show when={shown().status !== "active" && !shown().blocked}>
                  <Button data-kh-track="instance_details.backups_review" kind="tertiary" disabled={waiting()} onClick={() => void review().then(() => quote() && setStep(1))}>
                    {pending() === "quote" ? copy().calculating : say("Turn on backups")}
                  </Button>
                </Show>
              </Show>
            </div>
          </div>

          <Show when={shown().status !== "off" || shown().backups.length}>
            <SimpleTable
              label={say("Backups")}
              columns={[
                { key: "created", header: copy().created },
                { key: "size", header: say("Size") },
                { key: "actions", header: copy().actions, align: "end" },
              ]}
              rows={shown().backups.map((backup) => ({
                id: backup.id,
                cells: {
                  created: utc(backup.time),
                  size: size(backup.bytes),
                  actions: (
                    <Show when={may("services.delete")}>
                      <Button data-kh-track="instance_details.backup_restore"
                        kind="ghost"
                        size="sm"
                        icon={Restart16}
                        disabled={waiting() || Boolean(shown().current)}
                        onClick={() => {
                          setTyped("");
                          setRestoring(backup);
                        }}
                      >
                        {copy().restore}
                      </Button>
                    </Show>
                  ),
                },
              }))}
              empty={say("No backups yet")}
            />
          </Show>

          <Show when={step() === 1 && quote()}>
            {(offer) => (
              <Modal data-kh-track="instance_details.backups_details"
                heading={say("Turn on backups")}
                primaryText={say("Continue")}
                secondaryText={copy().cancelButton}
                onClose={() => setStep(0)}
                onPrimary={() => setStep(2)}
              >
                <p>{say("One automatic backup every night, kept for 7 days. {{price}} per month, added to each renewal.", { price: money(offer().monthlyPrice) })}</p>
                <dl class="kd-dl kd-dl--compact kd-modal-fields">
                  <div>
                    <dt>{copy().proratedCharge}</dt>
                    <dd><strong>{money(offer().amount)}</strong></dd>
                  </div>
                  <div>
                    <dt>{say("Backups at the next renewal")}</dt>
                    <dd>{money(offer().nextRenewalBackupAmount)}</dd>
                  </div>
                </dl>
                <InlineNotification kind="warning" lowContrast hideCloseButton class="kd-modal-note" title={say("Backups are kept on the same host as the server. Also keep your own copy of important data.")} />
                <Show when={priceChanged()}>
                  <InlineNotification kind="warning" lowContrast hideCloseButton role="alert" class="kd-modal-note" title={say("The price has changed. Check the new amount before paying.")} />
                </Show>
              </Modal>
            )}
          </Show>
          <Show when={step() === 2 && quote()}>
            {(offer) => (
              <Modal data-kh-track="instance_details.backups_payment"
                heading={say("Confirm the payment")}
                primaryText={pending() === "on" ? copy().working : say("Pay {{amount}} from balance", { amount: money(offer().amount) })}
                secondaryText={copy().cancelButton}
                primaryDisabled={waiting()}
                onClose={() => {
                  if (!pending()) setStep(0);
                }}
                onPrimary={() => void turnOn()}
              >
                <p>{say("{{amount}} will be taken from your balance, and backups will be turned on for {{server}}.", { amount: money(offer().amount), server: props.hostname })}</p>
              </Modal>
            )}
          </Show>
          <Show when={offOpen()}>
            <Modal data-kh-track="instance_details.backups_off"
              danger
              size="sm"
              heading={say("Turn off backups")}
              primaryText={pending() === "off" ? copy().working : say("Turn off backups")}
              secondaryText={copy().cancelButton}
              primaryDisabled={waiting()}
              onClose={() => {
                if (!pending()) setOffOpen(false);
              }}
              onPrimary={() => void turnOff()}
            >
              <p>{say("Backups stay on until the end of the paid period and are deleted 7 days later. The amount already paid is not refunded.")}</p>
            </Modal>
          </Show>
          <Show when={restoring()}>
            {(backup) => (
              <Modal data-kh-track="instance_details.backup_restore"
                danger
                size="sm"
                heading={say("Restore this backup?")}
                primaryText={pending() === "restore" ? copy().working : copy().restore}
                secondaryText={copy().cancelButton}
                primaryDisabled={waiting() || typed().trim() !== props.hostname}
                onClose={() => {
                  if (!pending()) setRestoring(null);
                }}
                onPrimary={() => void restore()}
              >
                <p>{say("The files of the server are replaced by the backup of {{date}}. Everything changed since then is lost. The server stops during the restore, then starts again.", { date: utc(backup().time) })}</p>
                <div class="kd-modal-fields">
                  <TextInput id="backup-hostname" label={say("Type {{hostname}} to confirm", { hostname: props.hostname })} value={typed()} onValue={setTyped} autocomplete="off" />
                </div>
              </Modal>
            )}
          </Show>
          <purchase.Popups />
        </Panel>
      )}
    </Show>
  );
}
