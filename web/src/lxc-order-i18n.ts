import { locale } from "./locale";
import { lxcOverlay } from "./lxc-overlay";

// Order steps, checkout and database menu. Other locales load from ./lxc-overlay (section "order").
export const ORDER_EN = {
  stepPlan: "Plan",
  stepSystem: "System",
  stepApps: "Apps",
  stepSettings: "Settings",
  next: "Next: {{step}}",
  traffic: "{{amount}} traffic",
  extraPorts: "{{n}} extra ports (TCP/UDP)",
  renewHelp: "Automatic renewals use this period. You can change it before the next renewal.",
  managedHelp: "With managed LXC, KmerHosting helps you run the operating system and core services.",
  version: "Version",
  popular: "Most popular",
  stable: "Stable",
  advanced: "Advanced",
  nameHelp: "Generated automatically. The LXD instance name and hostname will match.",
  sshHelp: "Without a key, set a root password in the Access tab once the server is ready.",
  finishTitle: "Finish every step first.",
  finishBody: "Go through {{steps}} with Next, then continue to checkout. You are on {{step}}.",
  postalCode: "Postal code",
  codeError: "This code could not be checked.",
  orderError: "The order could not be created.",
  databaseHosting: "Database Hosting",
  databases: "Databases",
  createDatabase: "Create a database",
  // The two policy names are links (components/OrderConsent.tsx).
  agreeTerms: "I agree to the {{terms}} and the {{refund}}.",
  termsOfService: "Terms of Service",
  refundPolicy: "Refund Policy",
};

export type OrderCopy = typeof ORDER_EN;

export function currentOrderCopy(): OrderCopy {
  return { ...ORDER_EN, ...lxcOverlay(locale(), "order") };
}

/** Section titles carry their step number ("2. Billing period", "٢. فترة الفوترة"); labels don't. */
export function stripStep(label: string) {
  return label.replace(/^\p{Nd}+\.\s*/u, "");
}
