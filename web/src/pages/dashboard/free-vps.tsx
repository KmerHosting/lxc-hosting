import { For, Show, createSignal } from "solid-js";
import { useNavigate } from "@solidjs/router";
import { ActionableNotification, Button, InlineNotification } from "@/components/ui/carbon";
import { PageHeader, Panel } from "@/components/dashboard/ui";
import { FREE_VPS } from "@/data/plans";
import { FreeVpsRequestPanel, useFreeVpsRequest } from "@/components/FreeVpsRequest";
import { FreeVpsRules, FreeVpsSteps } from "@/components/FreeVpsSteps";
import { FreeVpsWaitlist } from "@/components/FreeVpsWaitlist";
import { FreeVpsSkeleton } from "@/components/FreeVpsSkeleton";
import type { freeVpsProblem } from "@/lib/free-vps-form";
import { FREE_VPS_SIGN_IN_URL } from "@/lib/waitlist-intent";
import { currentAppsCopy } from "@/lxc-apps-i18n";
import { currentFreeVpsCopy } from "@/lxc-free-vps-i18n";
import { currentHostsCopy, fillHosts } from "@/lxc-hosts-i18n";
import { currentMiscCopy } from "@/lxc-misc-i18n";
import { locale } from "@/locale";
import ChevronRight16 from "@carbon/icons/es/chevron--right/16";
import { portalFetch } from "@/lib/portal-fetch";

// Free VPS: one small server per account, free indefinitely. New requests are open by invitation: an
// invited account goes through the steps and sends a request (POST /api/free-vps/requests), which an
// administrator approves; everyone else sees the waitlist.
type InstanceRow = { id: string; hostname: string; planCode: string; status: string };

export default function FreeVps() {
  const navigate = useNavigate();
  const copy = () => currentHostsCopy();
  const misc = () => currentMiscCopy();
  const free = () => currentFreeVpsCopy();
  const { request, loaded, reload } = useFreeVpsRequest();
  const [existing, setExisting] = createSignal<InstanceRow | null>(null);
  const [loading, setLoading] = createSignal(true);
  // End of the reservation; null for an account that is not invited.
  const [invitedUntil, setInvitedUntil] = createSignal<string | null>(null);
  const [invitation, setInvitation] = createSignal<"loading" | "known" | "failed">("loading");
  const [invitationProblem, setInvitationProblem] = createSignal<ReturnType<typeof freeVpsProblem> | null>(null);
  const [newRequest, setNewRequest] = createSignal(false);

  portalFetch("/api/instances")
    .then((response) => (response.ok ? response.json() : { instances: [] }))
    .then((payload: { instances?: InstanceRow[] }) => {
      setExisting((payload.instances || []).find((item) => item.planCode === "free") || null);
    })
    .catch(() => undefined)
    .finally(() => setLoading(false));

  const [signedOut, setSignedOut] = createSignal(false);

  async function loadInvitation() {
    setInvitation("loading");
    const response = await portalFetch("/api/free-vps/waitlist").catch(() => null);
    if (response?.status !== 401 && !response?.ok) {
      setInvitation("failed");
      return;
    }
    setSignedOut(response.status === 401);
    const payload = response.ok ? ((await response.json().catch(() => null)) as { invitation?: { expiresAt?: string } | null } | null) : null;
    const until = payload?.invitation?.expiresAt;
    setInvitedUntil(until && Date.parse(until) > Date.now() ? until : null);
    setInvitation("known");
  }
  void loadInvitation();

  // Until every answer is in, the page shows a skeleton of the form.
  const waiting = () => loading() || !loaded() || invitation() === "loading";
  // A pending or approved request blocks a new one; a rejected one allows it.
  const requestBlocks = () => {
    const current = request();
    return Boolean(current && (current.status === "pending" || current.status === "approved"));
  };
  const canRequest = () => !waiting() && !existing() && !requestBlocks();
  const invited = () => canRequest() && Boolean(invitedUntil());
  const showSteps = () => invited() && (!request() || newRequest());
  const untilText = () => new Date(invitedUntil()!).toLocaleString(locale(), { dateStyle: "long", timeStyle: "short" });

  const requestPanel = () => (
    <Show when={request()}>
      {(current) => (
        <FreeVpsRequestPanel
          request={current()}
          onChanged={() => void reload()}
          onNewRequest={invited() && !newRequest() ? () => setNewRequest(true) : undefined}
        />
      )}
    </Show>
  );
  const invitationNotice = () => (
    <Show when={invited()}>
      <InlineNotification class="kd-free-vps__notice" kind="success" lowContrast hideCloseButton title={fillHosts(free().invitedTitle, { date: untilText() })} subtitle={free().invitedText} />
    </Show>
  );

  return (
    <>
      <PageHeader title="Free VPS" lead={misc().freeVpsLead} />
      <Show
        when={showSteps()}
        fallback={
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
                <Show when={canRequest() && invitationProblem()}>
                  {(found) => <InlineNotification kind="error" lowContrast hideCloseButton role="alert" title={found().text(free(), copy())} />}
                </Show>
                {invitationNotice()}
                {requestPanel()}
                <Show when={canRequest() && !invitedUntil()}>
                  <Show
                    when={invitation() === "failed"}
                    fallback={
                      <>
                        {/* The invitation email leads here. Signed out, the page cannot know who is invited: the
                            Dashboard signs the customer in and leads back to this page. */}
                        <Show when={signedOut()}>
                          <ActionableNotification
                            class="kd-free-vps__notice"
                            kind="info"
                            lowContrast
                            inline
                            hideCloseButton
                            title={free().inviteSignIn}
                            actionLabel={misc().continueWithKmer}
                            onAction={() => window.location.assign(FREE_VPS_SIGN_IN_URL)}
                          />
                        </Show>
                        <FreeVpsWaitlist />
                      </>
                    }
                  >
                    <ActionableNotification
                      class="kd-free-vps__notice"
                      kind="error"
                      lowContrast
                      inline
                      hideCloseButton
                      role="alert"
                      title={free().inviteCheckFailed}
                      actionLabel={currentAppsCopy().retry}
                      onAction={() => void loadInvitation()}
                    />
                  </Show>
                </Show>
                {/* The request card already opens this VPS; servers without a request need their own button. */}
                <Show when={request()?.instanceId !== existing()?.id && existing()}>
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
                        {copy().openVps}
                      </Button>
                    </div>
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
                <FreeVpsRules />
              </Panel>
            </aside>
          </div>
        }
      >
        <div class="kd-stack">
          {invitationNotice()}
          {requestPanel()}
          <FreeVpsSteps
            onSent={reload}
            onInvitationEnded={(found) => {
              setInvitationProblem(() => found);
              setInvitedUntil(null);
            }}
          />
        </div>
      </Show>
    </>
  );
}
