// Same warning as the customer Dashboard (dash.kmerhosting.com): shown in the page when account
// credit will not cover the automatic renewals that are close: 7 days ahead for a monthly server,
// 30 days for a period of 3 months or more, like the renewal emails. No email (renewal reminders
// already exist). The campaign banner stays the slim strip above the header; this one sits in the
// content and mentions a running top-up bonus instead of competing with it. role="status": it is
// a passive warning, so it never takes keyboard focus (Carbon's default "alertdialog" does).
import { dash } from "@/lib/app-urls";
import { Show, createMemo, createSignal, onMount } from "solid-js";
import { ActionableNotification } from "@/components/ui/carbon";
import { topupBonusCampaign } from "@/components/site/PromoBanner";
import { campaignText } from "@/lib/campaign-text";
import { currentDashboardUiCopy } from "@/lxc-dashboard-ui-i18n";
import { RENEWAL_DAY_MS, renewalWarningDays } from "@/lib/renewal-window";
import { money } from "./ui";
import { portalFetch } from "@/lib/portal-fetch";

const HIDE_FOR_MS = 3 * RENEWAL_DAY_MS;
const HIDDEN_KEY = "kh-lxc-renewal-credit-hidden";
const CENTRAL_CREDIT_URL = dash("/?view=credit");

type RenewingInstance = {
  hostname: string;
  status: string;
  billingStatus?: string;
  autoRenew: boolean;
  cancelAt?: string | null;
  renewsAt: string | null;
  price: number | string;
  billingMonths: number;
  storageAddonBlocks?: number | null;
};

type RenewalShortfall = {
  count: number;
  totalUsd: number;
  shortfallUsd: number;
  firstDate: string;
  /** Servers in the warning: a dismissed warning stays dismissed until this list changes. */
  signature: string;
};

/** Same charge as the renewal job: monthly price (managed included) times months, plus storage add-ons. */
function renewalAmount(instance: RenewingInstance) {
  const months = Math.max(1, Number(instance.billingMonths || 1));
  return (
    Math.round(
      (Number(instance.price || 0) * months + Number(instance.storageAddonBlocks || 0) * months) *
        100,
    ) / 100
  );
}

function renewalShortfall(
  instances: RenewingInstance[],
  creditUsd: number,
  now = Date.now(),
): RenewalShortfall | null {
  const due = instances
    .filter((instance) => {
      if (
        !instance.autoRenew ||
        instance.cancelAt ||
        !["active", undefined].includes(instance.billingStatus as string | undefined)
      )
        return false;
      if (/deleted|cancel/i.test(String(instance.status))) return false;
      const at = Date.parse(instance.renewsAt || "");
      return (
        Number.isFinite(at) &&
        at <= now + renewalWarningDays(instance.billingMonths) * RENEWAL_DAY_MS &&
        renewalAmount(instance) > 0
      );
    })
    .sort((a, b) => Date.parse(a.renewsAt || "") - Date.parse(b.renewsAt || ""));
  if (!due.length) return null;
  const totalUsd =
    Math.round(due.reduce((sum, instance) => sum + renewalAmount(instance), 0) * 100) / 100;
  const shortfallUsd = Math.ceil((totalUsd - creditUsd) * 100) / 100;
  return shortfallUsd > 0
    ? {
        count: due.length,
        totalUsd,
        shortfallUsd,
        firstDate: due[0].renewsAt || "",
        signature: due.map((instance) => `${instance.hostname}@${instance.renewsAt}`).join("|"),
      }
    : null;
}

function hiddenFor(shortfall: RenewalShortfall) {
  try {
    const raw = JSON.parse(localStorage.getItem(HIDDEN_KEY) || "null") as {
      signature?: string;
      until?: number;
    } | null;
    // Dismissed for 3 days, for these servers only: another server coming close shows it again, a
    // small change of the exact amount does not.
    return Boolean(raw && raw.signature === shortfall.signature && Number(raw.until) > Date.now());
  } catch {
    return false;
  }
}

export function RenewalCreditBanner() {
  const ui = () => currentDashboardUiCopy();
  const campaign = topupBonusCampaign("lxc");
  const [data, setData] = createSignal<{ instances: RenewingInstance[]; credit: number } | null>(null);
  const [dismissed, setDismissed] = createSignal(0);

  onMount(() => {
    Promise.all([
      portalFetch("/api/instances").then((response) => (response.ok ? response.json() : { instances: [] })),
      portalFetch("/api/billing").then((response) => (response.ok ? response.json() : { balance: null })),
    ])
      .then(([instances, billing]) => {
        if (billing.balance !== null && billing.balance !== undefined) {
          setData({ instances: instances.instances || [], credit: Number(billing.balance) });
        }
      })
      .catch(() => undefined);
  });

  const shortfall = createMemo(() => {
    const current = data();
    return current ? renewalShortfall(current.instances, current.credit) : null;
  });
  const hidden = createMemo(() => {
    dismissed();
    const current = shortfall();
    return current ? hiddenFor(current) : false;
  });

  const lang = () => (typeof document === "undefined" ? "en" : document.documentElement.lang || "en");
  const fill = (text: string) => {
    const current = shortfall()!;
    const date = new Date(current.firstDate).toLocaleDateString(lang(), { month: "short", day: "numeric" });
    return text
      .replaceAll("{count}", () => String(current.count))
      .replaceAll("{total}", () => money(current.totalUsd))
      .replaceAll("{credit}", () => money(data()!.credit))
      .replaceAll("{shortfall}", () => money(current.shortfallUsd))
      .replaceAll("{date}", () => date);
  };
  const bonus = () => {
    const current = campaign();
    return current ? campaignText(current, lang()) : "";
  };

  return (
    <Show when={data() && shortfall() && !hidden()}>
      <ActionableNotification data-kh-track="renewal_credit_banner.renewal_credit_title"
        class="kd-renewal-banner"
        kind="warning"
        role="status"
        aria-label={ui().renewalCreditTitle}
        inline
        lowContrast
        title={ui().renewalCreditTitle}
        subtitle={
          <>
            {fill(shortfall()!.count === 1 ? ui().renewalCreditBodyOne : ui().renewalCreditBody)}
            <Show when={bonus()}>
              <span class="kd-renewal-banner__bonus">{bonus()}</span>
            </Show>
          </>
        }
        actionLabel={fill(ui().renewalCreditAction)}
        onAction={() => {
          window.location.href = `${CENTRAL_CREDIT_URL}&checkout_amount=${Math.max(5, shortfall()!.shortfallUsd).toFixed(2)}`;
        }}
        onClose={() => {
          // Hidden for three days, or until the list of servers in the warning changes.
          try {
            localStorage.setItem(HIDDEN_KEY, JSON.stringify({ signature: shortfall()!.signature, until: Date.now() + HIDE_FOR_MS }));
          } catch {
            // Blocked storage: the banner simply stays.
          }
          setDismissed((count) => count + 1);
        }}
      />
    </Show>
  );
}
