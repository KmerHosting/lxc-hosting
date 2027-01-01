import { dash } from "@/lib/app-urls";
import { Show, createSignal, onMount } from "solid-js";
import { ActionableNotification } from "@/components/ui/carbon";
import { currentDashboardUiCopy } from "@/lxc-dashboard-ui-i18n";

// Shown while an administrator views this account from the admin console (read-only session).
const CUSTOMER_DASHBOARD_URL = dash("/");

export function AdminViewBanner() {
  const ui = () => currentDashboardUiCopy();
  const [email, setEmail] = createSignal<string | null>(null);
  onMount(() => {
    fetch("/api/auth/me")
      .then((response) => response.json())
      .then((payload: { user?: { email?: string } | null; impersonation?: { readOnly?: boolean } | null }) => {
        if (payload.impersonation && payload.user?.email) setEmail(payload.user.email);
      })
      .catch(() => undefined);
  });
  const stop = async () => {
    await fetch("/api/auth/logout", { method: "POST" }).catch(() => null);
    window.location.href = CUSTOMER_DASHBOARD_URL;
  };
  return (
    <Show when={email()}>
      {(value) => (
        <ActionableNotification data-kh-notrack
          class="kd-admin-view"
          kind="warning"
          lowContrast
          inline
          hideCloseButton
          title={ui().adminViewTitle}
          subtitle={ui().adminViewText.replace("{email}", value())}
          actionLabel={ui().adminViewStop}
          onAction={() => void stop()}
        />
      )}
    </Show>
  );
}
