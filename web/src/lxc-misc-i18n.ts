import { locale } from "./locale";
import { normalizeLocale } from "@kmerhosting/i18n";
import { lxcOverlay } from "./lxc-overlay";

// Text that used to be hardcoded in routes and components. Other locales load from ./lxc-overlay (section "misc").
export const MISC_EN = {
  signInTitle: "Sign in with KmerHosting",
  signingInTitle: "Signing you in…",
  signInLead:
    "LXC hosting has no separate password. Your KmerHosting account is the single identity for this service.",
  signingInLead: "Creating your LXC session from your KmerHosting account.",
  openingDashboard: "Opening your dashboard…",
  signInSlow: "Signing in is taking longer than usual. Please try again.",
  signInNetwork: "We could not reach the LXC service. Check your connection and try again.",
  signInFailedTitle: "Sign-in unavailable",
  signInFailedText: "We could not open your LXC dashboard.",
  tryAgain: "Try again",
  backToLxc: "Back to LXC hosting",
  continueWithKmer: "Continue with KmerHosting",
  recoverTitle: "Recover your KmerHosting account",
  recoverLead: "Password recovery is handled by the central KmerHosting account service.",
  recoverAction: "Recover password",
  resetTitle: "Reset your KmerHosting password",
  resetLead: "LXC does not keep a separate password. Continue in your central account.",
  resetAction: "Open central password recovery",
  billingLead: "Servers deploy and renew from your shared KmerHosting account credit.",
  faqBillingQ: "How does billing work?",
  faqBillingA: "Servers are priced in USD and can be paid from account credit.",
  faqCreditQ: "How do I add credit?",
  faqCreditA:
    "Open the Central Account Dashboard and go to Billing, then Account credit. Confirmed top-ups are reflected here automatically.",
  faqDocsQ: "Do invoices and receipts exist?",
  faqDocsA: "Yes. Paid server orders create billing documents that remain available here.",
  filterAll: "All",
  filterRunning: "Running",
  filterFrozen: "Frozen",
  filterStopped: "Stopped",
  filterDeploying: "Deploying",
  filterSuspended: "Suspended",
  filterFailed: "Failed",
  menuDashboard: "Dashboard",
  menuBilling: "Billing & credits",
  menuProfile: "Profile settings",
  storageTitle: "Need more storage?",
  storageBody:
    "Add 30 GB for $1/month after deployment. The first charge is prorated to your current renewal date, then the storage add-on renews with the server.",
  extraStorage: "Extra storage",
  notRunning: "Not running",
  sshKeysTitle: "SSH keys",
  sshKeysHelp: "Public keys allowed to log in as root. Add or remove them at any time, up to 20 keys.",
  sshKeysNeedRunning: "Start the instance to manage its SSH keys.",
  sshKeyLabel: "Public key",
  addSshKey: "Add key",
  removeSshKey: "Remove key",
  removeSshKeyHelp: "{{fingerprint}} will no longer be able to log in to this instance.",
  noSshKeys: "No SSH keys installed.",
  sshKeyType: "Type",
  sshKeyFingerprint: "Fingerprint",
  sshKeyComment: "Comment",
  loadMore: "Load more",
  timeRange: "Time range",
  range1h: "Last hour",
  range6h: "Last 6 hours",
  range24h: "Last 24 hours",
  networkThroughput: "Network throughput",
  networkDown: "Download",
  networkUp: "Upload",
  cpuMemoryChart: "CPU and memory",
  certificate: "Certificate",
  certIssued: "Certificate issued",
  certPending: "Certificate pending",
  activatedOn: "Activated {{date}}",
  editPort: "Edit port",
  savePort: "Save port",
};

export type LxcMiscCopy = typeof MISC_EN;

export function currentMiscCopy(): LxcMiscCopy {
  return { ...MISC_EN, ...lxcOverlay(locale(), "misc") };
}
