import { Show } from "solid-js";
import { ActionableNotification } from "@/components/ui/carbon";
import { dash } from "@/lib/app-urls";
import { member } from "@/lib/member-access";
import { currentDashboardUiCopy } from "@/lxc-dashboard-ui-i18n";
import { say } from "@/portal-text";

// Shown to a member while they work on somebody else's account. The button ends this session: the dash
// opens the portal again, on whichever account is chosen there.
export function MemberBanner(props: { account?: { email?: string | null; fullName?: string | null } | null }) {
  const leave = async () => {
    await fetch("/api/auth/logout", { method: "POST" }).catch(() => null);
    window.location.href = dash("/");
  };
  return (
    <Show when={member() && props.account?.email}>
      {(email) => (
        <ActionableNotification data-kh-track="member_banner.you_working_account"
          class="kd-admin-view"
          kind="info"
          lowContrast
          inline
          hideCloseButton
          title={say("You are working on the account of {{name}}", { name: props.account?.fullName || email() })}
          subtitle={email()}
          actionLabel={currentDashboardUiCopy().openCustomerDashboard}
          onAction={() => void leave()}
        />
      )}
    </Show>
  );
}
