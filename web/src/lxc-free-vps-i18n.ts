import { locale } from "./locale";
import { lxcOverlay } from "./lxc-overlay";

// Steps of an invited Free VPS request. Other locales load from ./lxc-overlay (section "freeVps").
export const FREE_VPS_EN = {
  invitedTitle: "A Free VPS place is reserved for you until {{date}}",
  invitedText: "Complete the steps below and send your request before this date.",
  inviteSignIn: "Have you received an invitation? Sign in to use your place.",
  inviteCheckFailed: "Your invitation could not be checked.",
  stepServer: "Server",
  stepSend: "Review and send",
  appHelp: "Install a ready-to-use app on your own domain, with HTTPS. Apps that need more resources than the Free VPS has cannot be selected.",
  // {{aup}} is a link to the Acceptable Use Policy, named by aupName.
  acceptUse: "I will not use this VPS for phishing, malware, spam, attacks, crypto mining, piracy or anything illegal. If I do, it may be terminated without notice. See the {{aup}} to learn more.",
  aupName: "Acceptable Use Policy",
  send: "Send for activation",
  sendLocked: "Tick the box to send your request.",
  errInvitationRequired: "This account has no Free VPS invitation. We will email you when a place is reserved for you.",
  errInvitationExpired: "Your reservation has ended. You are on the waitlist again and can receive a new invitation.",
  errSshKey: "The SSH key is not valid. Paste one public key on a single line, or leave the field empty.",
  errApp: "This app is not available with these choices. Choose another app or another system.",
  errAppDomain: "The domain of your app does not point to the chosen server, or is already in use. Check it again.",
};

export type FreeVpsCopy = typeof FREE_VPS_EN;

export function currentFreeVpsCopy(): FreeVpsCopy {
  return { ...FREE_VPS_EN, ...lxcOverlay(locale(), "freeVps") };
}
