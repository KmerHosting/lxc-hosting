import { Show, createSignal, onCleanup, onMount } from "solid-js";
import { Icon } from "@/components/ui/icon";
import { retryPending } from "@/lib/retry-once";
import CheckmarkFilled20 from "@carbon/icons/es/checkmark--filled/20";
import CloudOffline20 from "@carbon/icons/es/cloud--offline/20";

// Offline pill (also while an action waits for the server), then "back online" for 4 seconds once the browser reconnects.
export function ConnectionStatus(props: { offlineLabel: string; onlineLabel: string; retryLabel: string }) {
  const [state, setState] = createSignal<"idle" | "offline" | "back">("idle");
  onMount(() => {
    let timer = 0;
    const goOffline = () => {
      window.clearTimeout(timer);
      setState("offline");
    };
    const goOnline = () => {
      setState((current) => (current === "offline" ? "back" : current));
      window.clearTimeout(timer);
      timer = window.setTimeout(() => setState((current) => (current === "back" ? "idle" : current)), 4000);
    };
    if (!navigator.onLine) goOffline();
    window.addEventListener("offline", goOffline);
    window.addEventListener("online", goOnline);
    onCleanup(() => {
      window.clearTimeout(timer);
      window.removeEventListener("offline", goOffline);
      window.removeEventListener("online", goOnline);
    });
  });
  const offline = () => state() === "offline" || retryPending();
  return (
    <Show when={state() !== "idle" || retryPending()}>
      <div class="kh-connection">
        <div class={`kh-connection__pill${offline() ? "" : " kh-connection__pill--online"}`} role="status" aria-live="polite">
          <Icon icon={offline() ? CloudOffline20 : CheckmarkFilled20} size={20} />
          <span>{retryPending() ? props.retryLabel : offline() ? props.offlineLabel : props.onlineLabel}</span>
        </div>
      </div>
    </Show>
  );
}
