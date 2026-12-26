import { locale } from "./locale";
import { lxcOverlay } from "./lxc-overlay";

// Steps of an invited Free VPS request. Other locales load from ./lxc-overlay (section "freeVps").
export const FREE_VPS_EN = {
  invitedTitle: "A Free VPS place is reserved for you until {{date}}",
  invitedText: "Complete the steps below and send your request before this date.",
  inviteSignIn: "Have you received an invitation? Sign in to use your place.",
  inviteCheckFailed: "Your invitation could not be checked.",
  stepServer: "Server",
  stepShare: "Share and send",
  appHelp: "Install a ready-to-use app on your own domain, with HTTPS. Apps that need more resources than the Free VPS has cannot be selected.",
  shareIntro: "Share the message below in 5 different groups about computer science, programming, hosting or cloud.",
  shareMessage: "Message to share",
  shareText: "1$ VPS for small personal projects such as testing sandboxes, learning Linux, and more.",
  copy: "Copy",
  shareOn: "Share on",
  shotsTitle: "Your 5 screenshots",
  shotsHelp: "Add one screenshot of each post.",
  shotsDrop: "Drop your screenshots here, or choose them. PNG, JPEG or WebP.",
  shotsCount: "{{n}} of 5",
  shotsPreparing: "Preparing your images…",
  shotAlt: "Screenshot {{n}}",
  shotRemove: "Remove screenshot {{n}}",
  shotsSame: "This image is already added. Use 5 different screenshots.",
  shotsMany: "Only 5 screenshots are needed. Remove one to add another.",
  shotType: "{{name}} is not a PNG, JPEG or WebP image.",
  shotTooLarge: "{{name}} is too large. Use a smaller image.",
  privacy: "Hide private information before you upload: phone numbers, email addresses, private messages, other people’s names and photos, passwords.",
  shotsDeleted: "Screenshots are deleted after the review.",
  // {{terms}} is a link to the Terms of Service.
  acceptUse: "I will not use this VPS for phishing, malware, spam, attacks, crypto mining, piracy or anything illegal. If I do, it may be terminated without notice. See the {{terms}} to learn more.",
  send: "Send for activation",
  sendLocked: "Add 5 screenshots and tick the box to send your request.",
  errInvitationRequired: "This account has no Free VPS invitation. We will email you when a place is reserved for you.",
  errInvitationExpired: "Your reservation has ended. You are on the waitlist again and can receive a new invitation.",
  errShotsRequired: "Add 5 screenshots to send your request.",
  errShotInvalid: "One of your images could not be read. Replace it with a PNG, JPEG or WebP screenshot.",
  errShotsIdentical: "Some of your screenshots are the same. Use 5 different ones.",
  errUpload: "Your screenshots could not be uploaded. Check your connection, then send again.",
  errSshKey: "The SSH key is not valid. Paste one public key on a single line, or leave the field empty.",
  errApp: "This app is not available with these choices. Choose another app or another system.",
  errAppDomain: "The domain of your app does not point to the chosen server, or is already in use. Check it again.",
};

export type FreeVpsCopy = typeof FREE_VPS_EN;

export function currentFreeVpsCopy(): FreeVpsCopy {
  return { ...FREE_VPS_EN, ...lxcOverlay(locale(), "freeVps") };
}
