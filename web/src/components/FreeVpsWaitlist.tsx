import { Show, createSignal } from "solid-js";
import { Button, InlineNotification } from "@/components/ui/carbon";
import { Panel } from "@/components/dashboard/ui";
import { currentHostsCopy } from "@/lxc-hosts-i18n";
import { locale } from "@/locale";

// Shown instead of the request form while new Free VPS requests are closed (YTS_FREE_VPS_CLOSED).
export function FreeVpsWaitlist() {
  const copy = () => currentHostsCopy();
  const [joined, setJoined] = createSignal(false);
  const [busy, setBusy] = createSignal(false);
  const [failed, setFailed] = createSignal(false);

  void fetch("/api/free-vps/waitlist")
    .then((response) => (response.ok ? response.json() : null))
    .then((payload: { joined?: boolean } | null) => {
      if (payload?.joined) setJoined(true);
    })
    .catch(() => undefined);

  async function join() {
    setBusy(true);
    setFailed(false);
    const response = await fetch("/api/free-vps/waitlist", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ locale: locale() }),
    }).catch(() => null);
    if (response?.status === 401) {
      window.location.href = "/login";
      return;
    }
    setBusy(false);
    if (response?.ok) setJoined(true);
    else setFailed(true);
  }

  return (
    <Panel title={joined() ? copy().waitJoinedTitle : copy().waitTitle}>
      <div class="kd-stack" role="status" aria-live="polite">
        <p>{joined() ? copy().waitJoinedText : copy().waitText}</p>
        <Show when={failed()}>
          <InlineNotification kind="error" lowContrast hideCloseButton title={copy().waitFailed} />
        </Show>
        <Show when={!joined()}>
          <div>
            <Button disabled={busy()} onClick={() => void join()}>
              {copy().waitJoin}
            </Button>
          </div>
        </Show>
        <p class="kd-muted">{copy().waitPaid}</p>
      </div>
    </Panel>
  );
}
