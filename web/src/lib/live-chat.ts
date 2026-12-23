// Brevo Conversations live chat, opened from the support pop-up of the status screens.
type BrevoWindow = Window & { BrevoConversationsID?: string; BrevoConversations?: (...args: unknown[]) => void };

export function openLiveChat(handlers: { onOpen?: () => void; onError: (kind: "open" | "load") => void }) {
  const w = window as BrevoWindow;
  w.BrevoConversationsID = "6a7aedcf6b45c5291c0206b5";

  const revealChat = () => {
    if (typeof w.BrevoConversations !== "function") {
      handlers.onError("open");
      return;
    }
    handlers.onOpen?.();
    window.requestAnimationFrame(() => {
      w.BrevoConversations?.("show");
      w.BrevoConversations?.("openChat", true);
    });
  };

  if (typeof w.BrevoConversations === "function") {
    revealChat();
    return;
  }

  let script = document.getElementById("brevo-conversations-loader") as HTMLScriptElement | null;
  const handleLoadError = () => handlers.onError("load");

  if (!script) {
    script = document.createElement("script");
    script.id = "brevo-conversations-loader";
    script.async = true;
    script.src = "https://conversations-widget.brevo.com/brevo-conversations.js";
    script.addEventListener("load", revealChat, { once: true });
    script.addEventListener("error", handleLoadError, { once: true });
    document.head.appendChild(script);
    return;
  }

  script.addEventListener("load", revealChat, { once: true });
  script.addEventListener("error", handleLoadError, { once: true });
}
