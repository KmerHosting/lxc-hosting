import { locale } from "./locale";
import { lxcOverlay } from "./lxc-overlay";

// Server location step and Free VPS requests. Other locales load from ./lxc-overlay (section "hosts").
export const HOSTS_EN = {
  serverLocation: "Server location",
  serverLocationHelp: "Choose the server that will host your VPS. It stays on this server.",
  badgeRecommended: "Recommended",
  continentEurope: "Europe",
  badgeHighDemand: "High demand · may be slower at peak times",
  badgeMaintenance: "Under maintenance",
  fullForPlan: "Full for this plan",
  hostSwitched: "{{from}} is full for this plan, so {{to}} is selected.",
  noHostFits: "No server has room for this plan right now. Try again later or pick another plan.",
  hostsLoadError: "The server list could not be loaded. Your order uses the recommended server.",
  stepServer: "Your server",
  stepShare: "Share and prove it",
  shareIntro:
    "To get your Free VPS, share this link in three different places: groups, or posts on your social media ({{networks}}…). Then upload a screenshot of each of the three shares. Our team activates your VPS after review.",
  shareLink: "Link to share",
  country: "Country",
  countryHelp: "Where you are based. We use it for statistics only.",
  countryChoose: "Choose your country",
  countryRequired: "Choose your country.",
  proofNotice: "Your screenshots are only used to check your request. We delete them as soon as it has been reviewed.",
  reviewTime: "Review usually takes between 5 minutes and 1 hour, depending on how many requests are ahead of yours.",
  shareText: "Get your own VPS with full root access from $1 per month at KmerHosting.",
  shareLanguage: "Share language",
  shareMessage: "Message to share",
  copy: "Copy",
  copied: "Copied",
  shareNative: "Share",
  sharedWhere: "Where did you share it? (optional)",
  sharedWherePlaceholder: "A {{network}} group and a post on my profile…",
  heardFrom: "How did you hear about KmerHosting? (optional)",
  heardFromHelp: "Your answer helps us a lot: it shows us where to reach people like you and how to make our services better.",
  heardFromPlaceholder: "A friend, a YouTube video, a Facebook group, a search…",
  screenshot: "Screenshot of share {{n}}",
  screenshotHelp: "PNG, JPG or WebP, 5 MB at most.",
  screenshotChoose: "Choose an image",
  screenshotChange: "Change image",
  screenshotRemove: "Remove image",
  screenshotPreview: "Preview of your screenshot",
  screenshotType: "Use a PNG, JPG or WebP image.",
  screenshotSize: "This image is larger than 5 MB.",
  shareConfirm: "I have shared the links in three different places and the screenshots are genuine.",
  sendRequest: "Send my request",
  sendingRequest: "Sending your request…",
  back: "Back",
  next: "Next",
  errUsed: "This account has already used its Free VPS. Only one Free VPS is available per account.",
  errPending: "You already have a request under review. Cancel it first to send a new one.",
  errRate: "Too many attempts. Please try again tomorrow.",
  errClosed: "All Free VPS places are taken right now. Check back later, or pick a paid plan from $1/month.",
  errScreenshot: "The screenshot could not be accepted. Upload a PNG, JPG or WebP image of 5 MB or less.",
  errScreenshotsIdentical: "The three screenshots must show three different shares.",
  errHost: "This server is not available. Choose another server.",
  errGeneric: "Your request could not be sent. Try again in a moment.",
  myRequest: "My Free VPS request",
  tlSent: "Sent",
  tlReview: "Under review",
  tlApproved: "Approved",
  tlRejected: "Rejected",
  tlReady: "VPS ready",
  requestPending: "Our team is reviewing your request. You will get an email when it is approved or rejected.",
  requestApproved: "Your request is approved. Your VPS is being created.",
  requestReady: "Your VPS is ready.",
  requestRejected: "Your request was rejected.",
  rejectReason: "Reason: {{reason}}",
  requestServer: "Server: {{name}}",
  openVps: "Open my VPS",
  cancelRequest: "Cancel request",
  cancelling: "Cancelling…",
  cancelFailed: "The request could not be cancelled. Try again in a moment.",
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
