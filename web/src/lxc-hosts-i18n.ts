import { locale } from "./locale";
import { lxcOverlay } from "./lxc-overlay";

// Server location step and Free VPS requests. Other locales load from ./lxc-overlay (section "hosts").
export const HOSTS_EN = {
  serverLocation: "Server location",
  serverLocationHelp: "Choose the server that will host your VPS.",
  badgeRecommended: "Recommended",
  continentEurope: "Europe",
  badgeHighDemand: "High demand · may be slower at peak times",
  badgeMaintenance: "Under maintenance",
  fullForPlan: "Full for this plan",
  hostSwitched: "{{from}} is full for this plan, so {{to}} is selected.",
  noHostFits: "No server has room for this plan right now. Try again later or pick another plan.",
  hostsLoadError: "The server list could not be loaded. Your order uses the recommended server.",
  stepServer: "Your server",
  reviewTime: "Your VPS is usually ready in 5 minutes to 1 hour.",
  acceptUse: "I will not use this server for phishing, spam, malware, attacks on other systems, piracy or any illegal activity. I understand that my VPS will be suspended without notice if it is.",
  acceptUseRequired: "Accept the acceptable use rules to send your request.",
  errAcceptUse: "Accept the acceptable use rules to request a Free VPS.",
  sendRequest: "Send my request",
  sendingRequest: "Sending your request…",
  back: "Back",
  next: "Next",
  errUsed: "This account has already used its Free VPS. Only one Free VPS is available per account.",
  errPending: "You already have a request in preparation. Cancel it first to send a new one.",
  errRate: "Too many attempts. Please try again tomorrow.",
  errClosed: "All Free VPS places are taken right now. Check back later, or pick a paid plan from $1/month.",
  waitTitle: "Free VPS is full right now",
  waitText: "All our free servers are currently in use. Join the waitlist and we will email you as soon as new places open.",
  waitJoin: "Join the waitlist",
  waitJoinedTitle: "You're on the list",
  waitJoinedText: "We will email you when a Free VPS is available.",
  waitFailed: "You could not be added to the list. Try again in a moment.",
  waitPaid: "Want to deploy immediately? You can upgrade to a {{link}} anytime, from $1/month.",
  waitPaidLink: "Paid VPS",
  errHost: "This server is not available. Choose another server.",
  errGeneric: "Your request could not be sent. Try again in a moment.",
  myRequest: "My Free VPS request",
  tlSent: "Sent",
  tlReview: "In preparation",
  tlRejected: "Rejected",
  tlReady: "VPS ready",
  requestPending: "We are preparing your VPS. You will get an email when its creation starts.",
  requestApproved: "Your VPS is being created.",
  requestReady: "Your VPS is ready.",
  requestSuspended: "Your VPS is inactive.",
  requestSuspendedUntil: "Your VPS is inactive. Reactivate it before {{date}} to avoid deletion.",
  setupTitle: "Your server is being set up",
  setupHelp: "This usually takes 2 to 4 minutes. The page opens your server by itself when it is ready.",
  requestRejected: "Your request was rejected.",
  rejectReason: "Reason: {{reason}}",
  requestServer: "Server: {{name}}",
  openVps: "Open my VPS",
  cancelRequest: "Cancel request",
  cancelling: "Cancelling…",
  cancelFailed: "The request could not be cancelled. Try again in a moment.",
  cancelDialogTitle: "Cancel your Free VPS request?",
  cancelDialogKeep: "Keep my request",
  cancelDialogConfirm: "Cancel request",
  cancelReasonLabel: "Why are you cancelling? (optional)",
  cancelReasonHelp: "Your answer helps us improve the Free VPS.",
  cancelReasonPlaceholder: "Tell us more if you like",
  cancelChipSlow: "It takes too long",
  cancelChipProvider: "I found another provider",
  cancelChipMistake: "I made a mistake in my request",
  cancelChipNoNeed: "I no longer need a server",
  cancelChipLocation: "I want another server location",
  cancelChipSystem: "I want another operating system",
  newRequest: "Send a new request",
  heavyOsTitle: "This system may run slowly on this plan",
  heavyOsText: "{{os}} works best with at least {{need}} of RAM and this plan has {{have}}. You can still continue, or pick a lighter system or a bigger plan.",
};

export type HostsCopy = typeof HOSTS_EN;

export function currentHostsCopy(): HostsCopy {
  return { ...HOSTS_EN, ...lxcOverlay(locale(), "hosts") };
}

export function fillHosts(text: string, values: Record<string, unknown>) {
  return text.replace(/\{\{(\w+)\}\}/g, (_, key) => String(values[key] ?? ""));
}
