import { allowed, onWithdraw, saveConsent } from "@/lib/consent";

// Brevo Conversations live chat, shared by the support form, the sign-in screens and the status
// screens. Nothing of it is loaded before the visitor starts it: without the chat choice, the
// question of components/privacy-choices.tsx comes first.
type Brevo = ((...args: unknown[]) => void) & { kill?: () => void };
type BrevoWindow = Window & { BrevoConversationsID?: string; BrevoConversations?: Brevo; SibConversations?: unknown };
export type LiveChatHandlers = {
  onOpen?: () => void;
  onError: (kind: "open" | "load") => void;
  /** Where "Open a ticket" leads; without it, the support page of kmerhosting.com. */
  onTicket?: () => void;
};

const SCRIPT_ID = "brevo-conversations-loader";

let ask: ((handlers: LiveChatHandlers) => void) | null = null;
/** The dialog that asks before the first chat. */
export function onChatQuestion(show: (handlers: LiveChatHandlers) => void) {
  ask = show;
  return () => { if (ask === show) ask = null; };
}

/** A click on a chat button: the chat if it is allowed, otherwise the question. */
export function openLiveChat(handlers: LiveChatHandlers) {
  if (allowed("c")) startChat(handlers);
  else if (ask) ask(handlers);
  else handlers.onError("open");
}

/** "Start the chat": allows the chat and nothing else. False when the choice could not be saved. */
export async function allowChat(current: readonly ("a" | "i" | "c" | "m")[], handlers: LiveChatHandlers): Promise<boolean> {
  if (!(await saveConsent([...current.filter((category) => category !== "c"), "c"]))) return false;
  startChat(handlers);
  return true;
}

function startChat(handlers: LiveChatHandlers) {
  const w = window as BrevoWindow;
  w.BrevoConversationsID = "6a7aedcf6b45c5291c0206b5";

  const revealChat = () => {
    // Withdrawn while the script was loading.
    if (!allowed("c")) return;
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

  let script = document.getElementById(SCRIPT_ID) as HTMLScriptElement | null;
  const handleLoadError = () => {
    // A failed script stays failed: the next click loads a new one.
    document.getElementById(SCRIPT_ID)?.remove();
    handlers.onError("load");
  };

  if (!script) {
    script = document.createElement("script");
    script.id = SCRIPT_ID;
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

/** Stops the chat and erases what it kept in this browser for this site. */
export function stopChat() {
  const w = window as BrevoWindow;
  try { w.BrevoConversations?.kill?.(); } catch { /* removed below */ }
  document.getElementById(SCRIPT_ID)?.remove();
  document.querySelectorAll('[class^="brevo-conversations"], [id^="brevo-conversations"]').forEach((element) => element.remove());
  delete w.BrevoConversations;
  delete w.SibConversations;
  delete w.BrevoConversationsID;
  const ours = (name: string) => /^(Brevo|Sib)Conversations/.test(name);
  try {
    for (const name of Object.keys(window.localStorage)) if (ours(name)) window.localStorage.removeItem(name);
  } catch { /* storage blocked */ }
  for (const pair of document.cookie.split(";")) {
    const name = pair.split("=")[0].trim();
    if (!ours(name)) continue;
    for (const domain of ["", `;domain=${window.location.hostname}`, ";domain=.kmerhosting.com"]) document.cookie = `${name}=;max-age=0;path=/${domain}`;
  }
}

onWithdraw("c", stopChat);
