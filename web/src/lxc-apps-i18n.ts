import { locale } from "./locale";
import { normalizeLocale } from "@kmerhosting/i18n";
import { lxcOverlay } from "./lxc-overlay";

// Copy for the open-source app catalog (deploy page and instance Apps tab).
// Other locales load from ./lxc-overlay (section "apps"). App names, publishers and
// descriptions come from src/data/apps.ts and stay in English like the distribution list.
export const APPS_EN = {
  sectionTitle: "8. Open-source app (optional)",
  sectionHelp:
    "Install a ready-to-use app on your server, with HTTPS on a free KmerHosting address or on your own domain after a DNS check. You can uninstall it later from the dashboard.",
  none: "None",
  noneHelp: "Deploy a clean server with only the operating system.",
  search: "Search apps",
  allCategories: "All",
  byProvider: "by {{provider}}",
  disk: "About {{size}} disk",
  ram: "{{size}} RAM minimum",
  version: "Version {{version}}",
  fitSafe: "Safe to install on this plan",
  fitTight: "Works, but close to this plan's limits",
  fitBlocked: "Needs a larger plan",
  fitBlockedHelp: "Choose {{plan}} or larger for this app.",
  unsupportedDistro: "Not available on {{distro}}",
  supportedOn: "Runs on: {{distros}}",
  noResults: "No app matches your search.",
  selected: "Selected",
  summaryApp: "App",
  installNote: "Installs after the server is ready, on a KmerHosting address with HTTPS.",
  tabApps: "Apps",
  panelTitle: "Open-source apps",
  panelDescription:
    "Apps installed from the catalog. Each one has its own KmerHosting address with HTTPS.",
  installApp: "Install an app",
  installTitle: "Install an open-source app",
  installAction: "Install",
  installing: "Installing",
  queued: "Queued",
  installed: "Installed",
  failed: "Failed",
  uninstalling: "Uninstalling",
  waitingForServer: "Waits until the server is running.",
  installHelp: "Installation takes a few minutes. This page updates on its own.",
  openApp: "Open",
  signIn: "Sign-in details",
  signInTitle: "{{app}} sign-in details",
  signInHelp: "Read from your server. KmerHosting does not store these details.",
  retry: "Retry",
  uninstall: "Uninstall",
  uninstallTitle: "Uninstall {{app}}?",
  uninstallHelp:
    "This deletes {{app}} and all its data from the server, and removes {{domain}} and its certificate. This cannot be undone.",
  noApps: "No app installed. Install one from the catalog.",
  appsNeedRunning: "Start the server to install or manage apps.",
  address: "Address",
  status: "Status",
  queuedMessage: "{{app}} will be installed in a few minutes.",
  uninstallMessage: "{{app}} is being uninstalled.",
  retryMessage: "{{app}} installation was queued again.",
  freeSubdomain: "Use a free KmerHosting subdomain",
  freeSubdomainHelp:
    "Get a generated KmerHosting address with HTTPS for any port. No DNS to set up.",
  createSubdomain: "Create subdomain",
  freeSubdomainTag: "Free subdomain",
  appRouteTag: "App",
  appRouteHelp: "Managed from the Apps tab",
  freeSubdomainReady: "{{domain}} is online with HTTPS.",
  domainModeLabel: "Address type",
  modeFree: "Free KmerHosting subdomain",
  modeOwn: "My own domain",
  freeModeHelp:
    "You get a free address such as 3f9a.host173.kmerhosting.com, with HTTPS. Nothing to set up: choose the port of your app and create it.",
  ownStepsTitle: "Connect your domain in 3 steps",
  ownStep1: "Where your domain's DNS is managed (your registrar or DNS provider), add this record:",
  recordType: "Type",
  recordName: "Name",
  recordNameValue: "your domain or subdomain, for example files.example.com",
  recordValue: "Value",
  cloudflareNote: "On Cloudflare, turn the proxy off (grey cloud, DNS only).",
  ownStep2:
    "Wait until the record is active. This usually takes a few minutes and can take up to 24 hours.",
  ownStep3:
    "Enter the domain and the port of your app below, then add it. HTTPS is set up automatically.",
  appPort: "App port",
  appPortHelp:
    "The port your app listens on inside this server. Each address can point to a different app, for example 3000 for one and 8080 for another.",
  copied: "Copied",
  catWebsites: "Websites",
  catProductivity: "Productivity",
  catDeveloper: "Developer tools",
  catBackend: "Databases and backends",
  catAutomation: "Automation and AI",
  catAnalytics: "Monitoring and analytics",
  catCommunication: "Communication",
  catBusiness: "Business",
  catSecurity: "Security",
  catMedia: "Media",
  appAddressTitle: "App address",
  appFreeHelp:
    "The app gets a free address such as 3f9a.host173.kmerhosting.com, with HTTPS. Nothing to set up.",
  ownStep3App:
    "Check the DNS below. The app can only use your domain once the check passes. HTTPS is set up automatically.",
  ownDomainLabel: "Your domain",
  checkDns: "Check DNS",
  checkingDns: "Checking…",
  dnsOk: "{{domain}} points to this server.",
  dnsBad: "{{domain}} does not point to this server yet.",
  dnsBadHelp:
    "Every A record of the domain must point to the address above, with the Cloudflare proxy off. DNS changes can take a few minutes, up to 24 hours. Check again once the record is updated.",
  dnsCheckFirst: "Check the DNS of your domain before continuing.",
  dnsExpected: "Must point to",
  dnsFound: "Points to now",
  dnsNone: "no A record found",
  changeAddress: "Change address",
  moveTitle: "Change the address of {{app}}",
  moveCurrent: "Current address: {{domain}}",
  moveFreeHelp:
    "The app moves to a new free address such as 3f9a.host173.kmerhosting.com, with HTTPS.",
  moveWhatHappens: "What happens",
  addressAuto: "{{app}} is updated to use the new address automatically.",
  addressNone: "{{app}} does not store its address, so nothing else changes.",
  addressManual:
    "{{app}} keeps its old address in its own settings: after the change, update it there.",
  moveOldRemoved: "{{domain}} is removed only once the new address works.",
  moveQueued: "{{app}} is moving to its new address. This takes a few minutes.",
  moving: "Changing address",
  movingHelp:
    "The new address is being set up. The current address keeps working until it is ready.",
  movingTo: "Moving to {{domain}}",
  addAddressTitle: "Add a web address",
  ownStep3Domains:
    "Enter your domain below and select “Check DNS”. Once the check passes, enter the port of your app and add the domain. HTTPS is set up automatically.",
  panelDescriptionOwn:
    "Apps installed from the catalog. Each one gets its own address with HTTPS: a free KmerHosting subdomain or your own domain.",
  categoriesLabel: "App categories",
  installNoteAddress: "Installs after the server is ready, on the address you choose, with HTTPS.",
  checkoutDnsRequired:
    "To continue with your own domain, check its DNS first, or use the free subdomain.",
  stepChooseApp: "Choose the app",
  stepChooseAddress: "Choose its address",
  nextChooseAddress: "Next: choose the address",
  backStep: "Back",
  installNamed: "Install {{app}}",
  changeApp: "Change app",
  addressStepLead: "Choose where {{app}} will be reachable. You can change it later.",
};

export type LxcAppsCopy = typeof APPS_EN;

export function interpolateApps(template: string, values: Record<string, string | number>) {
  return template.replace(/\{\{(\w+)\}\}/g, (_match, key: string) => String(values[key] ?? ""));
}

export function currentAppsCopy(): LxcAppsCopy {
  return { ...APPS_EN, ...lxcOverlay(locale(), "apps") };
}
