import { Show, createSignal } from "solid-js";
import { Button, InlineNotification, Modal } from "@/components/ui/carbon";
import { StatusDot } from "@/components/dashboard/ui";
import { currentHostsCopy } from "@/lxc-hosts-i18n";
import { currentMiscCopy } from "@/lxc-misc-i18n";
import { FREE_VPS_SIGN_IN_URL, rememberWaitlistClick, takeWaitlistClick, withoutJoinRequest } from "@/lib/waitlist-intent";
import { locale } from "@/locale";
import { portalFetch } from "@/lib/portal-fetch";

// Bottom of the Free VPS card, instead of the request form, while new requests are closed (YTS_FREE_VPS_CLOSED).
// onRefused: the server keeps the place of somebody invited, or with a request, since the page was opened.
export function FreeVpsWaitlist(props: { onRefused: () => void }) {
  const copy = () => currentHostsCopy();
  const [joined, setJoined] = createSignal(false);
  const [busy, setBusy] = createSignal(false);
  const [failed, setFailed] = createSignal(false);
  const [owner, setOwner] = createSignal(false);
  const [askLeave, setAskLeave] = createSignal(false);
  const [leaveFailed, setLeaveFailed] = createSignal(false);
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
      const address = withoutJoinRequest(window.location.href);
      if (address) window.history.replaceState(window.history.state, "", address);
      const clicked = takeWaitlistClick() || Boolean(address);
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

  async function leave() {
    setBusy(true);
    setLeaveFailed(false);
    const response = await portalFetch("/api/free-vps/waitlist", { method: "DELETE" }).catch(() => null);
    if (response?.status === 401) {
      window.location.href = FREE_VPS_SIGN_IN_URL;
      return;
    }
    setBusy(false);
    setAskLeave(false);
    if (response?.ok) setJoined(false);
    else if (response?.status === 409) props.onRefused();
    else setLeaveFailed(true);
  }

  return (
    <div class="kd-plan-card__waitlist" role="status" aria-live="polite">
      <Show
        when={!joined()}
        fallback={
          <>
            <StatusDot tone="positive">{copy().waitJoinedTitle}</StatusDot>
            <p class="kd-muted">{copy().waitJoinedText}</p>
            <Show when={leaveFailed()}>
              <InlineNotification kind="error" lowContrast hideCloseButton title={copy().waitLeaveFailed} />
            </Show>
            <Button data-kh-track="free_vps_waitlist.wait_leave" kind="tertiary" onClick={() => setAskLeave(true)}>
              {copy().waitLeave}
            </Button>
          </>
        }
      >
        <p class="kd-muted">{copy().waitText}</p>
        <Show when={failed()}>
          <InlineNotification kind="error" lowContrast hideCloseButton title={copy().waitFailed} />
        </Show>
        <Show when={!owner()} fallback={<InlineNotification kind="info" lowContrast hideCloseButton title={currentMiscCopy().freeVpsAlready} />}>
          <Show when={signedOut()}>
            <p class="kd-muted">{currentMiscCopy().signInLead}</p>
          </Show>
          <Button data-kh-track="free_vps_waitlist.continue_kmer" disabled={busy() || checking()} onClick={() => (signedOut() ? signIn() : void join())}>
            {signedOut() ? currentMiscCopy().continueWithKmer : copy().waitJoin}
          </Button>
        </Show>
      </Show>
      <Show when={askLeave()}>
        <Modal data-kh-track="free_vps_waitlist.wait_leave_title"
          size="sm"
          danger
          heading={copy().waitLeaveTitle}
          onClose={() => setAskLeave(false)}
          primaryText={busy() ? copy().waitLeaving : copy().waitLeave}
          secondaryText={copy().waitLeaveKeep}
          primaryDisabled={busy()}
          onPrimary={() => void leave()}
        >
          <p>{copy().waitLeaveText}</p>
        </Modal>
      </Show>
    </div>
  );
}
