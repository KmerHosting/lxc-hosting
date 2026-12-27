import { Show, createSignal } from "solid-js";
import { A } from "@solidjs/router";
import { Button, InlineNotification } from "@/components/ui/carbon";
import { Panel } from "@/components/dashboard/ui";
import { currentHostsCopy } from "@/lxc-hosts-i18n";
import { currentMiscCopy } from "@/lxc-misc-i18n";
import { FREE_VPS_SIGN_IN_URL, rememberWaitlistClick, takeWaitlistClick } from "@/lib/waitlist-intent";
import { locale } from "@/locale";
import { portalFetch } from "@/lib/portal-fetch";

// Shown instead of the request form while new Free VPS requests are closed (YTS_FREE_VPS_CLOSED).
export function FreeVpsWaitlist() {
  const copy = () => currentHostsCopy();
  // The sentence around the link, so each language keeps its own word order.
  const paidParts = () => copy().waitPaid.split("{{link}}");
  const [joined, setJoined] = createSignal(false);
  const [busy, setBusy] = createSignal(false);
  const [failed, setFailed] = createSignal(false);
  const [owner, setOwner] = createSignal(false);
  const [checking, setChecking] = createSignal(true);
  // Signed out, the page cannot know whether the visitor is on the list: it says so and offers to sign in.
  const [signedOut, setSignedOut] = createSignal(false);

  void portalFetch("/api/free-vps/waitlist")
    .then(async (response) => {
      if (response.status === 401) {
        setSignedOut(true);
        return;
      }
      if (!response.ok) return;
      const payload = (await response.json()) as { joined?: boolean };
      // The Dashboard button "Join the waitlist" leads here with ?join=waitlist.
      const clicked = takeWaitlistClick() || new URLSearchParams(window.location.search).get("join") === "waitlist";
      if (payload.joined) setJoined(true);
      else if (clicked) await join();
    })
    .catch(() => undefined)
    .finally(() => setChecking(false));

  function signIn() {
    rememberWaitlistClick();
    window.location.href = FREE_VPS_SIGN_IN_URL;
  }

  async function join() {
    setBusy(true);
    setFailed(false);
    const response = await portalFetch("/api/free-vps/waitlist", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ locale: locale() }),
    }).catch(() => null);
    if (response?.status === 401) {
      signIn();
      return;
    }
    setBusy(false);
    if (response?.ok) setJoined(true);
    else if (response?.status === 409) setOwner(true);
    else setFailed(true);
  }

  return (
    <Panel title={joined() ? copy().waitJoinedTitle : copy().waitTitle}>
      <div class="kd-stack" role="status" aria-live="polite">
        <p>{joined() ? copy().waitJoinedText : copy().waitText}</p>
        <Show when={failed()}>
          <InlineNotification kind="error" lowContrast hideCloseButton title={copy().waitFailed} />
        </Show>
        <Show when={!joined() && signedOut()}>
          <p>{currentMiscCopy().signInLead}</p>
          <div>
            <Button onClick={signIn}>{currentMiscCopy().continueWithKmer}</Button>
          </div>
        </Show>
        <Show when={owner()}>
          <InlineNotification kind="info" lowContrast hideCloseButton title={currentMiscCopy().freeVpsAlready} />
        </Show>
        <Show when={!joined() && !signedOut() && !owner()}>
          <div>
            <Button disabled={busy() || checking()} onClick={() => void join()}>
              {copy().waitJoin}
            </Button>
          </div>
        </Show>
        <p class="kd-muted">
          {paidParts()[0]}
          <A href="/deploy" class="kd-plain-link">
            {copy().waitPaidLink}
          </A>
          {paidParts()[1]}
        </p>
      </div>
    </Panel>
  );
}
