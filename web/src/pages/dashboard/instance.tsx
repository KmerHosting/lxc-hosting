import { locale } from "@/locale";
import { say, sayServer } from "@/portal-text";
import { useInstallable } from "@/lib/hosts";
import { currentProvisionCopy, monthsLabel } from "@/lxc-provision-i18n";
import { For, Match, Show, Switch, createEffect, createMemo, createSignal, on, onCleanup, type JSX } from "solid-js";
import { useParams } from "@solidjs/router";
import {
  ActionableNotification,
  Button,
  CarbonLink,
  CodeSnippet,
  CopyButton,
  InlineNotification,
  Modal,
  NumberInput,
  PasswordInput,
  ProgressBar,
  ProgressIndicator,
  Select,
  SkeletonText,
  Tabs,
  Tag,
  TextArea,
  TextInput,
} from "@/components/ui/carbon";
import { Icon } from "@/components/ui/icon";
import ChevronRight14 from "@carbon/icons/es/chevron--right/16";
import Calendar16 from "@carbon/icons/es/calendar/16";
import Camera16 from "@carbon/icons/es/camera/16";
import Chip20 from "@carbon/icons/es/chip/20";
import DataBase16 from "@carbon/icons/es/data--base/16";
import DataBase20 from "@carbon/icons/es/data--base/20";
import Earth16 from "@carbon/icons/es/earth/16";
import Earth20 from "@carbon/icons/es/earth/20";
import Checkmark16 from "@carbon/icons/es/checkmark/16";
import Close16 from "@carbon/icons/es/close/16";
import Edit16 from "@carbon/icons/es/edit/16";
import Launch16 from "@carbon/icons/es/launch/16";
import Meter20 from "@carbon/icons/es/meter/20";
import Network20 from "@carbon/icons/es/network--3/20";
import Password16 from "@carbon/icons/es/password/16";
import Pause16 from "@carbon/icons/es/pause/16";
import Play16 from "@carbon/icons/es/play/16";
import Power16 from "@carbon/icons/es/power/16";
import Renew16 from "@carbon/icons/es/renew/16";
import Reset16 from "@carbon/icons/es/reset/16";
import Restart16 from "@carbon/icons/es/restart/16";
import Terminal16 from "@carbon/icons/es/terminal/16";
import Tools16 from "@carbon/icons/es/tools/16";
import TrashCan16 from "@carbon/icons/es/trash-can/16";
import Upgrade16 from "@carbon/icons/es/upgrade/16";
import Application16 from "@carbon/icons/es/application/16";
import Application20 from "@carbon/icons/es/application/20";
import Login16 from "@carbon/icons/es/login/16";
import { Fact, FeedbackToasts, Kpi, PageHeader, Panel, SimpleTable, StatusDot, StatusTag, KpiRowSkeleton, PanelSkeleton, PageBreadcrumb } from "@/components/dashboard/ui";
import { BackupsPanel } from "@/components/dashboard/BackupsPanel";
import { LineChart } from "@/components/dashboard/LineChart";
import { currentDashboardUiCopy } from "@/lxc-dashboard-ui-i18n";
import { billingPeriods, billingTotal, distributions, managedMonthlyPrice, plans, supportLabel, withCodename, type BillingMonths } from "@/data/plans";
import { currentDashboardCopy } from "@/lxc-dashboard-i18n";
import { interpolateInstance, currentInstanceCopy } from "@/lxc-instance-i18n";
import { currentMiscCopy } from "@/lxc-misc-i18n";
import { currentHostsCopy } from "@/lxc-hosts-i18n";
import { regionLabel } from "@/lib/region";
import { CountryFlag } from "@/components/CountryFlag";
import { OsLogo } from "@/components/OsLogo";
import { nextSampleDelay, repeatWhileVisible } from "@/lib/visible-refresh";
import { OsHeavyNotice } from "@/components/OsHeavyNotice";
import { AppCatalogPicker, AppChoiceDetails, AppLogo, isAppSelectable } from "@/components/apps/AppCatalogPicker";
import { DomainDnsField, DomainChoice, OwnDomainOnly, OwnDomainSteps, dnsCheck } from "@/components/apps/DomainChoice";
import { appAddressUpdate, appFit, findApp, formatDisk } from "@/data/apps";
import { appLogoUrl } from "@/data/app-logos";
import { interpolateApps, currentAppsCopy } from "@/lxc-apps-i18n";
import { LxcStatusScreen } from "@/components/site/PlatformGate";
import { backupMonthlyPrice } from "@/lib/backup-price";
import { portalFetch } from "@/lib/portal-fetch";
import { signInUrl } from "@/components/BalanceDialog";
import { createPurchase, here } from "@/lib/purchase";
import { takeDraft, type PurchaseDraft } from "@/lib/purchase-draft";
import { belongsTo, micros, nextStep } from "@/lib/purchase-resume";

type Metric = {
  sampledAt: string;
  status: string;
  cpuPercent: number;
  memoryUsedBytes: number;
  memoryTotalBytes: number;
  diskUsedBytes: number;
  diskTotalBytes: number;
  networkRxBps: number;
  networkTxBps: number;
  processes: number;
  uptimeSeconds: number;
};

type Confirm = {
  kind: "action" | "rescue" | "snapshot-delete" | "snapshot-restore" | "subscription" | "domain-delete" | "ssh-key-delete" | "app-uninstall";
  value: string;
  title: string;
  description: string;
};

/** A paid change of this server, kept while the customer tops up. */
type ServerDraft = { instanceId: string; targetPlan?: string };
const SERVER_PURCHASES = ["vps-upgrade", "vps-storage", "vps-retry"] as const;
const SNAPSHOTS_TAB = 4;
const BILLING_TAB = 5;

function bytes(value: number, rate = false) {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let amount = Number(value || 0);
  let unit = 0;
  while (amount >= 1024 && unit < units.length - 1) {
    amount /= 1024;
    unit += 1;
  }
  return `${amount >= 10 || unit === 0 ? amount.toFixed(0) : amount.toFixed(1)} ${units[unit]}${rate ? "/s" : ""}`;
}

function uptime(seconds: number, notRunning = "Not running") {
  if (!seconds) return notRunning;
  const days = Math.floor(seconds / 86400);
  const hours = Math.floor((seconds % 86400) / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  return [days ? `${days}d` : "", hours ? `${hours}h` : "", `${minutes}m`].filter(Boolean).join(" ");
}

const row = (label: JSX.Element, value: JSX.Element) => (
  <div>
    <dt>{label}</dt>
    <dd>{value}</dd>
  </div>
);

export default function InstanceDetails() {
  const params = useParams();
  const id = () => params.id ?? "";
  const copy = () => currentDashboardCopy();
  const detailCopy = () => currentInstanceCopy();
  const misc = () => currentMiscCopy();
  const ui = () => currentDashboardUiCopy();
  const appsCopy = () => currentAppsCopy();
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const [payload, setPayload] = createSignal<any>(null);
  const [metrics, setMetrics] = createSignal<Metric[]>([]);
  const [range, setRange] = createSignal<"1h" | "6h" | "24h">("24h");
  const [loading, setLoading] = createSignal(true);
  const [loadStatus, setLoadStatus] = createSignal<number | null>(null);
  const [error, setError] = createSignal<string | null>(null);
  const [message, setMessage] = createSignal<string | null>(null);
  const [pending, setPending] = createSignal<string | null>(null);
  const [snapshotName, setSnapshotName] = createSignal("");
  const [confirm, setConfirm] = createSignal<Confirm | null>(null);
  const installable = useInstallable();
  const [reinstallOpen, setReinstallOpen] = createSignal(false);
  const [reinstallDistro, setReinstallDistro] = createSignal("");
  const [upgradeTarget, setUpgradeTarget] = createSignal("");
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const [upgradeQuote, setUpgradeQuote] = createSignal<any>(null);
  const [upgradeOpen, setUpgradeOpen] = createSignal(false);
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const [storageQuote, setStorageQuote] = createSignal<any>(null);
  // Two pop-ups: 1 the details, 2 the payment. 0: closed.
  const [storageStep, setStorageStep] = createSignal<0 | 1 | 2>(0);
  // One key per quote: paying twice for the same quote buys one block.
  let storageKey: string = crypto.randomUUID();
  const [priceChanged, setPriceChanged] = createSignal(false);
  const [tab, setTab] = createSignal(0);
  const purchase = createPurchase();
  let draftRead = false;
  const [rootPasswordOpen, setRootPasswordOpen] = createSignal(false);
  const [newRootPassword, setNewRootPassword] = createSignal("");
  const [confirmRootPassword, setConfirmRootPassword] = createSignal("");
  const [renewalMonths, setRenewalMonths] = createSignal<BillingMonths>(1);
  const [domainName, setDomainName] = createSignal("");
  const [domainPort, setDomainPort] = createSignal<number | null>(null);
  const [editingDomainId, setEditingDomainId] = createSignal<string | null>(null);
  const [appPickerOpen, setAppPickerOpen] = createSignal(false);
  const [appChoice, setAppChoice] = createSignal<string | null>(null);
  // The install dialog has two steps so the address choice cannot be missed: 1 app, 2 address.
  const [appStep, setAppStep] = createSignal<1 | 2>(1);
  const [appDomain, setAppDomain] = createSignal("");
  const [moveTarget, setMoveTarget] = createSignal<{ id: string; slug: string; name: string; domain: string } | null>(null);
  const [moveDomain, setMoveDomain] = createSignal("");
  const dnsEndpoint = () => `/api/instances/${id()}/domains/check`;
  const webDns = dnsCheck(dnsEndpoint());
  const appDns = dnsCheck(dnsEndpoint());
  const moveDns = dnsCheck(dnsEndpoint());
  const [credentials, setCredentials] = createSignal<{ app: string; text: string } | null>(null);
  const [sshKeys, setSshKeys] = createSignal<{ type: string; fingerprint: string; comment: string }[] | null>(null);
  const [sshKeyInput, setSshKeyInput] = createSignal("");
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const [extraEvents, setExtraEvents] = createSignal<any[]>([]);
  const [eventsCursor, setEventsCursor] = createSignal<string | null | undefined>(undefined);
  const [inlinePortId, setInlinePortId] = createSignal<string | null>(null);
  const [inlinePort, setInlinePort] = createSignal(80);

  async function load(quiet = false) {
    const instanceId = id();
    try {
      const detailResponse = await portalFetch(`/api/instances/${instanceId}`);
      if (detailResponse.status === 401) {
        window.location.href = signInUrl(here());
        return;
      }
      if (!detailResponse.ok) setLoadStatus(detailResponse.status);
      if (!detailResponse.ok) throw new Error((await detailResponse.json()).error || detailCopy().serverNotCreated);
      setLoadStatus(null);
      setPayload(await detailResponse.json());
      setError(null);
      // Read once the server is on screen: an expired session keeps the draft for after the sign-in.
      if (!draftRead) {
        draftRead = true;
        void resumePurchase();
      }
    } catch (err) {
      if (!quiet) setError(err instanceof Error ? err.message : say("Action failed"));
    } finally {
      if (!quiet) setLoading(false);
    }
  }

  // The chart is loaded on its own: the server records one sample every five minutes. A failed
  // refresh keeps the chart that is shown.
  async function loadMetrics() {
    const instanceId = id();
    const shown = range();
    try {
      const response = await portalFetch(`/api/instances/${instanceId}/metrics?range=${shown}`);
      if (response.ok && instanceId === id() && shown === range()) setMetrics((await response.json()).metrics || []);
    } catch {
      // Tried again at the next refresh.
    }
  }

  // The page now and every 10 seconds (4 while the server is being created), the chart now and
  // when its next sample is due, only while the tab is visible: both catch up when it is shown again.
  createEffect(
    on([id, () => settingUp() || rescueMoving()], () => {
      void load();
      onCleanup(repeatWhileVisible(() => load(true), () => (settingUp() || rescueMoving() ? 4_000 : 10_000)));
    }),
  );
  createEffect(
    on([id, range], () => {
      void loadMetrics();
      onCleanup(repeatWhileVisible(loadMetrics, () => nextSampleDelay(metrics().at(-1)?.sampledAt)));
    }),
  );

  const instance = () => payload()?.instance;
  // The order is paid or approved and the server is not created yet (2 to 4 minutes). A memo, so
  // that only a change of state restarts the reload timer.
  const settingUp = createMemo(() => ["paid", "provisioning"].includes(instance()?.orderStatus));
  const rescueMoving = createMemo(() => ["starting", "ending"].includes(payload()?.rescue?.state));
  createEffect(
    on([() => instance()?.id, () => instance()?.billingMonths], ([, months]) => {
      if (months) setRenewalMonths(months);
    }),
  );

  /** Only there when rescue mode is turned on for the portal. */
  const rescueState = () => payload()?.rescue?.state as "starting" | "active" | "ending" | null | undefined;
  const rescueEnd = () =>
    new Date(payload()?.rescue?.endsAt).toLocaleString(locale(), { timeZone: "UTC", day: "numeric", month: "short", hour: "2-digit", minute: "2-digit", timeZoneName: "short" });
  const changeRescue = async (start: boolean) => {
    setPending("rescue");
    setMessage(null);
    setError(null);
    try {
      const response = await portalFetch(`/api/instances/${id()}/rescue`, { method: start ? "POST" : "DELETE" });
      const result = await response.json();
      if (!response.ok) throw new Error(sayServer(result.error) || say("Action failed"));
      await load(true);
    } catch (err) {
      setError(err instanceof Error ? err.message : say("Action failed"));
    } finally {
      setPending(null);
      setConfirm(null);
    }
  };

  const runAction = async (action: string) => {
    setPending(action);
    setMessage(null);
    setError(null);
    try {
      const response = await portalFetch(`/api/instances/${id()}/actions`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ action }),
      });
      const result = await response.json();
      if (!response.ok) throw new Error(sayServer(result.error) || detailCopy().serverNotCreated);
      setMessage(say("Request accepted. This page will update automatically."));
      await load(true);
    } catch (err) {
      setError(err instanceof Error ? err.message : say("Action failed"));
    } finally {
      setPending(null);
      setConfirm(null);
    }
  };

  const createSnapshot = async () => {
    const name = snapshotName().trim();
    if (!/^[a-z0-9][a-z0-9-]{0,47}$/.test(name)) {
      setError(detailCopy().snapshotHelp);
      return;
    }
    setPending("snapshot-create");
    setError(null);
    try {
      const response = await portalFetch(`/api/instances/${id()}/snapshots`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ name }),
      });
      const result = await response.json();
      if (!response.ok) throw new Error(sayServer(result.error) || say("Action failed"));
      setMessage(say("Changes saved."));
      setSnapshotName("");
      await load(true);
    } catch (err) {
      setError(err instanceof Error ? err.message : say("Action failed"));
    } finally {
      setPending(null);
    }
  };

  const deleteSnapshot = async (name: string) => {
    setPending(`delete-${name}`);
    setError(null);
    try {
      const response = await portalFetch(`/api/instances/${id()}/snapshots`, {
        method: "DELETE",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ name }),
      });
      const result = await response.json();
      if (!response.ok) throw new Error(sayServer(result.error) || say("Action failed"));
      setMessage(say("Changes saved."));
      await load(true);
    } catch (err) {
      setError(err instanceof Error ? err.message : say("Action failed"));
    } finally {
      setPending(null);
      setConfirm(null);
    }
  };

  const restoreSnapshot = async (name: string) => {
    setPending(`restore-${name}`);
    setMessage(null);
    setError(null);
    try {
      const response = await portalFetch(`/api/instances/${id()}/snapshots`, {
        method: "PUT",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ name }),
      });
      const result = await response.json();
      if (!response.ok) throw new Error(sayServer(result.error) || say("Action failed"));
      setMessage(say("Request accepted. This page will update automatically."));
      await load(true);
    } catch (err) {
      setError(err instanceof Error ? err.message : say("Action failed"));
    } finally {
      setPending(null);
      setConfirm(null);
    }
  };

  const reinstallOperatingSystem = async () => {
    const distribution = reinstallDistro();
    if (!distribution) return;
    setPending("reinstall");
    setMessage(null);
    setError(null);
    try {
      const response = await portalFetch(`/api/instances/${id()}/reinstall`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ distribution }),
      });
      const result = await response.json();
      if (!response.ok) throw new Error(sayServer(result.error) || say("Action failed"));
      setMessage(say("Request accepted. This page will update automatically."));
      await load(true);
    } catch (err) {
      setError(err instanceof Error ? err.message : say("Action failed"));
    } finally {
      setPending(null);
      setReinstallOpen(false);
    }
  };

  const updateSubscription = async (action: "schedule_cancel" | "resume") => {
    setPending(action);
    setMessage(null);
    setError(null);
    try {
      const response = await portalFetch(`/api/instances/${id()}/subscription`, {
        method: "PATCH",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ action }),
      });
      const result = await response.json();
      if (!response.ok) throw new Error(sayServer(result.error) || say("Action failed"));
      setMessage(
        action === "schedule_cancel" ? say("Cancellation scheduled for {{date}}.", { date: new Date(result.cancelAt).toLocaleDateString(locale()) }) : say("The cancellation is removed. Automatic renewal is on."),
      );
      await load(true);
    } catch (err) {
      setError(err instanceof Error ? err.message : say("Action failed"));
    } finally {
      setPending(null);
      setConfirm(null);
    }
  };

  const updateBillingPeriod = async () => {
    const months = renewalMonths();
    setPending("billing-period");
    setMessage(null);
    setError(null);
    try {
      const response = await portalFetch(`/api/instances/${id()}/subscription`, {
        method: "PATCH",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ action: "set_billing_period", billingMonths: months }),
      });
      const result = await response.json();
      if (!response.ok) throw new Error(sayServer(result.error) || say("Action failed"));
      setMessage(say("Next renewals: {{period}}.", { period: monthsLabel(currentProvisionCopy(), months) }));
      await load(true);
    } catch (err) {
      setError(err instanceof Error ? err.message : say("Action failed"));
    } finally {
      setPending(null);
    }
  };

  const serverOrder = (kind: (typeof SERVER_PURCHASES)[number], amount: unknown, targetPlan?: string, idempotencyKey: string = crypto.randomUUID()) => ({
    kind,
    data: { instanceId: id(), targetPlan } satisfies ServerDraft,
    amountMicros: micros(Number(amount || 0)),
    idempotencyKey,
    path: `/dashboard/instances/${id()}`,
  });

  /** The session ended: sign in, then back to this server. */
  const signedOut = (response: Response) => {
    if (response.status !== 401) return false;
    window.location.href = signInUrl(here());
    return true;
  };

  /** Back from a top-up: a new quote, then the purchase the customer had confirmed, once. */
  const resumePurchase = async () => {
    const saved = SERVER_PURCHASES.map((kind) => takeDraft<ServerDraft>(kind)).find(Boolean) as PurchaseDraft<ServerDraft> | undefined;
    if (!saved || saved.data.instanceId !== id()) return;
    const accountId = await purchase.ready;
    if (!belongsTo(saved, accountId)) return;
    const step = (amountMicros: number) => nextStep(saved, { accountId, amountMicros, consent: true });
    if (saved.kind === "vps-upgrade" && saved.data.targetPlan) {
      await reviewUpgrade(saved.data.targetPlan);
      if (!upgradeQuote()) return;
      const next = step(micros(Number(upgradeQuote().amount)));
      if (next === "finish") await submitUpgrade();
      else if (next === "changed") setPriceChanged(true);
    } else if (saved.kind === "vps-storage") {
      setTab(BILLING_TAB);
      await reviewStorageAddon(saved.idempotencyKey);
      if (!storageQuote()) return;
      const next = step(micros(Number(storageQuote().amount)));
      if (next === "finish") await purchaseStorageAddon();
      else if (next === "changed") {
        setStorageStep(1);
        setPriceChanged(true);
        // The storage row is far down the page: say it on top too.
        setError(say("The price has changed. Check the new amount before paying."));
      }
    } else if (saved.kind === "vps-retry" && retryCharges()) {
      // The amount of an order never changes, and the server refuses a retry already under way.
      if (step(saved.amountMicros) === "finish") await retryProvisioning();
    }
  };

  const reviewUpgrade = async (targetPlan: string) => {
    setPending("upgrade-quote");
    setError(null);
    setPriceChanged(false);
    setUpgradeQuote(null);
    try {
      const response = await portalFetch(`/api/instances/${id()}/upgrade?plan=${encodeURIComponent(targetPlan)}`);
      if (signedOut(response)) return;
      const result = await response.json();
      if (!response.ok) throw new Error(sayServer(result.error) || say("Action failed"));
      setUpgradeTarget(targetPlan);
      setUpgradeQuote(result.quote);
      setUpgradeOpen(true);
    } catch (err) {
      setError(err instanceof Error ? err.message : say("Action failed"));
    } finally {
      setPending(null);
    }
  };

  // Free VPS stopped after 7 days without use: started again with one click.
  const reactivate = async () => {
    setPending("reactivate");
    setError(null);
    setMessage(null);
    try {
      const response = await portalFetch(`/api/instances/${id()}/subscription`, {
        method: "PATCH",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ action: "reactivate_free" }),
      });
      const result = await response.json().catch(() => ({}));
      if (!response.ok) throw new Error(sayServer(result.error) || misc().freeVpsReactivateFailed);
      if (result.started === false) setError(misc().freeVpsReactivateFailed);
      else setMessage(misc().freeVpsReactivated);
      await load(true);
    } catch (err) {
      setError(err instanceof Error ? err.message : misc().freeVpsReactivateFailed);
    } finally {
      setPending(null);
    }
  };

  const submitUpgrade = async () => {
    const targetPlan = upgradeTarget();
    if (!targetPlan) return;
    setPending("upgrade");
    setError(null);
    setMessage(null);
    try {
      const response = await portalFetch(`/api/instances/${id()}/upgrade`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ targetPlan }),
      });
      if (signedOut(response)) return;
      const result = await response.json();
      if (!response.ok && (await purchase.refused(result, serverOrder("vps-upgrade", upgradeQuote()?.amount, targetPlan)))) {
        setUpgradeOpen(false);
        return;
      }
      if (!response.ok) throw new Error(sayServer(result.error) || say("Action failed"));
      setMessage(say("Request accepted. {{amount}} was paid from your balance. This page will update automatically.", { amount: `$${Number(result.amount).toFixed(2)}` }));
      setUpgradeOpen(false);
      await load(true);
    } catch (err) {
      setError(err instanceof Error ? err.message : say("Action failed"));
    } finally {
      setPending(null);
    }
  };

  const reviewStorageAddon = async (key: string = crypto.randomUUID()) => {
    setPending("storage-quote");
    setError(null);
    setPriceChanged(false);
    storageKey = key;
    setStorageQuote(null);
    try {
      const response = await portalFetch(`/api/instances/${id()}/storage-addon?blocks=1`);
      if (signedOut(response)) return;
      const result = await response.json();
      if (!response.ok) throw new Error(sayServer(result.error) || say("Action failed"));
      setStorageQuote(result.quote);
    } catch (err) {
      setError(err instanceof Error ? err.message : say("Action failed"));
    } finally {
      setPending(null);
    }
  };

  const purchaseStorageAddon = async () => {
    setPending("storage-addon");
    setError(null);
    setMessage(null);
    try {
      const response = await portalFetch(`/api/instances/${id()}/storage-addon`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ blocks: 1, idempotencyKey: storageKey }),
      });
      if (signedOut(response)) return;
      const result = await response.json();
      if (!response.ok && (await purchase.refused(result, serverOrder("vps-storage", storageQuote()?.amount, undefined, storageKey)))) return;
      if (!response.ok) throw new Error(sayServer(result.error) || say("Action failed"));
      setMessage(
        result.status === "queued"
          ? say("Request accepted. {{amount}} was paid from your balance. This page will update automatically.", { amount: `$${Number(result.amount).toFixed(2)}` })
          : say("30 GB added. {{amount}} was paid from your balance.", { amount: `$${Number(result.amount).toFixed(2)}` }),
      );
      setStorageQuote(null);
      await load(true);
    } catch (err) {
      setError(err instanceof Error ? err.message : say("Action failed"));
    } finally {
      setStorageStep(0);
      setPending(null);
    }
  };

  const retryProvisioning = async () => {
    setPending("retry-provisioning");
    setError(null);
    setMessage(null);
    try {
      const response = await portalFetch(`/api/instances/${id()}/retry-provisioning`, { method: "POST" });
      if (signedOut(response)) return;
      const result = await response.json();
      if (!response.ok && (await purchase.refused(result, serverOrder("vps-retry", result.requiredUsd)))) return;
      if (!response.ok) throw new Error(sayServer(result.error) || say("Action failed"));
      setMessage(say("Request accepted. This page will update automatically."));
      await load(true);
    } catch (err) {
      setError(err instanceof Error ? err.message : say("Action failed"));
    } finally {
      setPending(null);
    }
  };

  const rotateRootPassword = async () => {
    if (newRootPassword().length < 10) {
      setError(say("Use at least 10 characters for the root password."));
      return;
    }
    if (newRootPassword() !== confirmRootPassword()) {
      setError(say("Root password confirmation does not match."));
      return;
    }
    setPending("root-password");
    setError(null);
    setMessage(null);
    try {
      const response = await portalFetch(`/api/instances/${id()}/root-password`, {
        method: "PATCH",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ password: newRootPassword() }),
      });
      const result = await response.json();
      if (!response.ok) throw new Error(sayServer(result.error) || say("Action failed"));
      setMessage(say("Root password changed. KmerHosting does not store it."));
      setNewRootPassword("");
      setConfirmRootPassword("");
      setRootPasswordOpen(false);
    } catch (err) {
      setError(err instanceof Error ? err.message : say("Action failed"));
    } finally {
      setPending(null);
    }
  };

  const addDomain = async () => {
    const editing = editingDomainId();
    setPending(editing ? "domain-edit" : "domain-add");
    setError(null);
    setMessage(null);
    try {
      const response = await portalFetch(`/api/instances/${id()}/domains`, {
        method: editing ? "PATCH" : "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(
          editing
            ? { id: editing, targetPort: domainPort() }
            : { domain: domainName(), targetPort: domainPort() },
        ),
      });
      const result = await response.json();
      if (!response.ok) throw new Error(sayServer(result.error) || say("Action failed"));
      setMessage(editing ? say("Changes saved.") : interpolateApps(appsCopy().freeSubdomainReady, { domain: result.domain.domain }));
      setDomainName("");
      setDomainPort(null);
      setEditingDomainId(null);
      webDns.reset();
      await load(true);
    } catch (err) {
      setError(err instanceof Error ? err.message : say("Action failed"));
    } finally {
      setPending(null);
    }
  };

  // "Retry" on a failed route fills the form again: an own domain goes back through the DNS check.
  const retryDomain = (domain: { domain: string; targetPort: number; generated?: boolean }) => {
    setEditingDomainId(null);
    setDomainPort(domain.targetPort);
    setDomainName(domain.domain);
    if (!domain.generated) void webDns.run(domain.domain);
    document.getElementById("web-domain-add-title")?.scrollIntoView({ behavior: "smooth", block: "start" });
  };

  const loadSshKeys = async () => {
    try {
      const response = await portalFetch(`/api/instances/${id()}/ssh-keys`);
      const result = await response.json();
      setSshKeys(response.ok ? result.keys : null);
    } catch {
      setSshKeys(null);
    }
  };

  const instanceRunning = createMemo(() => instance()?.status === "running");
  createEffect(
    on([instanceRunning, id], ([running]) => {
      if (running) void loadSshKeys();
    }),
  );

  const addSshKey = async () => {
    setPending("ssh-key-add");
    setError(null);
    setMessage(null);
    try {
      const response = await portalFetch(`/api/instances/${id()}/ssh-keys`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ publicKey: sshKeyInput() }),
      });
      const result = await response.json();
      if (!response.ok) throw new Error(sayServer(result.error) || say("Action failed"));
      setMessage(say("Changes saved."));
      setSshKeyInput("");
      await Promise.all([loadSshKeys(), load(true)]);
    } catch (err) {
      setError(err instanceof Error ? err.message : say("Action failed"));
    } finally {
      setPending(null);
    }
  };

  const removeSshKey = async (fingerprint: string) => {
    setPending("ssh-key-remove");
    setError(null);
    setMessage(null);
    try {
      const response = await portalFetch(`/api/instances/${id()}/ssh-keys`, {
        method: "DELETE",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ fingerprint }),
      });
      const result = await response.json();
      if (!response.ok) throw new Error(sayServer(result.error) || say("Action failed"));
      setMessage(say("Changes saved."));
      setConfirm(null);
      await Promise.all([loadSshKeys(), load(true)]);
    } catch (err) {
      setError(err instanceof Error ? err.message : say("Action failed"));
    } finally {
      setPending(null);
    }
  };

  const nextEventsCursor = () => (eventsCursor() !== undefined ? eventsCursor() : (payload()?.eventsNextBefore ?? null));

  const loadMoreEvents = async () => {
    const cursor = nextEventsCursor();
    if (!cursor) return;
    setPending("events-more");
    setError(null);
    try {
      const response = await portalFetch(`/api/instances/${id()}/events?limit=20&before=${cursor}`);
      const result = await response.json();
      if (!response.ok) throw new Error(sayServer(result.error) || say("Action failed"));
      setExtraEvents((current) => [...current, ...result.events]);
      setEventsCursor(result.nextBefore);
    } catch (err) {
      setError(err instanceof Error ? err.message : say("Action failed"));
    } finally {
      setPending(null);
    }
  };

  const saveDomainPort = async (domainId: string) => {
    setPending(`domain-port-${domainId}`);
    setError(null);
    setMessage(null);
    try {
      const response = await portalFetch(`/api/instances/${id()}/domains`, {
        method: "PATCH",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ id: domainId, targetPort: inlinePort() }),
      });
      const result = await response.json();
      if (!response.ok) throw new Error(sayServer(result.error) || say("Action failed"));
      setMessage(say("Changes saved."));
      setInlinePortId(null);
      await load(true);
    } catch (err) {
      setError(err instanceof Error ? err.message : say("Action failed"));
    } finally {
      setPending(null);
    }
  };

  const deleteDomain = async (domainId: string) => {
    setPending(`domain-delete-${domainId}`);
    setError(null);
    setMessage(null);
    try {
      const response = await portalFetch(`/api/instances/${id()}/domains`, {
        method: "DELETE",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ id: domainId }),
      });
      const result = await response.json();
      if (!response.ok) throw new Error(sayServer(result.error) || say("Action failed"));
      setMessage(say("Changes saved."));
      await load(true);
    } catch (err) {
      setError(err instanceof Error ? err.message : say("Action failed"));
    } finally {
      setPending(null);
      setConfirm(null);
    }
  };

  const appRequest = async (key: string, method: "POST" | "PATCH" | "DELETE", body: Record<string, unknown>, success: (name: string) => string) => {
    setPending(key);
    setError(null);
    setMessage(null);
    try {
      const response = await portalFetch(`/api/instances/${id()}/apps`, {
        method,
        headers: { "content-type": "application/json" },
        body: JSON.stringify(body),
      });
      const result = await response.json();
      if (!response.ok) throw new Error(sayServer(result.error) || say("Action failed"));
      setMessage(success(findApp(result.app?.slug)?.name || ""));
      await load(true);
      return true;
    } catch (err) {
      setError(err instanceof Error ? err.message : say("Action failed"));
      return false;
    } finally {
      setPending(null);
    }
  };

  const installApp = async () => {
    const slug = appChoice();
    if (!slug) return;
    if (!appDns.verified(appDomain())) return;
    const ok = await appRequest("app-install", "POST", { slug, domain: appDomain().trim() }, (name) =>
      interpolateApps(appsCopy().queuedMessage, { app: name }),
    );
    if (ok) {
      setAppPickerOpen(false);
      setAppStep(1);
      setAppChoice(null);
      setAppDomain("");
      appDns.reset();
    }
  };

  const openMoveDialog = (app: { id: string; slug: string; domain: string }, name: string) => {
    setMoveTarget({ id: app.id, slug: app.slug, name, domain: app.domain });
    setMoveDomain("");
    moveDns.reset();
  };

  const changeAppAddress = async () => {
    const target = moveTarget();
    if (!target) return;
    if (!moveDns.verified(moveDomain())) return;
    const ok = await appRequest(
      `app-move-${target.id}`,
      "PATCH",
      { id: target.id, action: "domain", domain: moveDomain().trim() },
      (name) => interpolateApps(appsCopy().moveQueued, { app: name }),
    );
    if (ok) setMoveTarget(null);
  };

  const retryApp = (appId: string) => appRequest(`app-retry-${appId}`, "PATCH", { id: appId }, (name) => interpolateApps(appsCopy().retryMessage, { app: name }));

  const uninstallApp = async (appId: string) => {
    await appRequest(`app-uninstall-${appId}`, "DELETE", { id: appId }, (name) => interpolateApps(appsCopy().uninstallMessage, { app: name }));
    setConfirm(null);
  };

  const showCredentials = async (appId: string, name: string) => {
    setPending(`app-credentials-${appId}`);
    setError(null);
    try {
      const response = await portalFetch(`/api/instances/${id()}/apps?credentials=${encodeURIComponent(appId)}`);
      const result = await response.json();
      if (!response.ok) throw new Error(sayServer(result.error) || say("Action failed"));
      setCredentials({ app: name, text: String(result.credentials || "").trim() || "-" });
    } catch (err) {
      setError(err instanceof Error ? err.message : say("Action failed"));
    } finally {
      setPending(null);
    }
  };

  const latest = () => metrics().at(-1);
  const chart = createMemo(() =>
    metrics().map((metric) => ({
      time: new Date(metric.sampledAt).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }),
      cpu: Number(metric.cpuPercent),
      memory: metric.memoryTotalBytes ? Number(((metric.memoryUsedBytes / metric.memoryTotalBytes) * 100).toFixed(2)) : 0,
      rx: Number(metric.networkRxBps),
      tx: Number(metric.networkTxBps),
      uptimeHours: Number((Number(metric.uptimeSeconds || 0) / 3600).toFixed(2)),
    })),
  );

  // Values derived from the loaded instance; the main view renders only once it is there.
  const status = () => (settingUp() ? "deploying" : String(instance()?.status).toLowerCase());
  const busy = () => Boolean(pending()) || status() === "deploying";
  const ssh = () => (instance()?.sshPort ? `ssh -p ${instance().sshPort} root@${instance().sshHost}` : say("SSH is available once the server is ready."));
  const currentPlan = () => plans.find((plan) => plan.code === instance()?.planCode);
  // The Free VPS is not in the price list: every paid plan is larger.
  const availableUpgrades = () => {
    const current = currentPlan();
    return instance()?.planCode === "free" ? plans : current ? plans.filter((plan) => plan.price > current.price && plan.vcpu >= current.vcpu) : [];
  };
  const showUpgradeRow = () => availableUpgrades().length > 0 && instance()?.billingStatus === "active" && Boolean(instance()?.autoRenew || instance()?.freeUpgrade);
  const upgradeRow = () => (
    <div class="kd-action-row">
      <div>
        <h3>{detailCopy().upgradePlan}</h3>
        <p>{instance().freeUpgrade ? detailCopy().freeUpgradeHelp : detailCopy().upgradeHelp}</p>
      </div>
      <div class="kd-action-row__controls">
        <Select data-kh-track="instance_details.choose_larger"
          id="upgrade-plan"
          label={detailCopy().chooseLarger}
          hideLabel
          value={upgradeTarget()}
          onChange={setUpgradeTarget}
          options={[
            { value: "", text: detailCopy().chooseLarger },
            ...availableUpgrades().map((plan) => ({
              value: plan.code,
              text: `${plan.name} - $${managedMonthlyPrice(plan.price, instance().managed).toFixed(2)}/mo - ${plan.vcpu} vCPU, ${plan.ram} RAM, ${plan.ssd} SSD`,
            })),
          ]}
        />
        <Button data-kh-track="instance_details.review_upgrade" icon={Upgrade16} disabled={busy() || !upgradeTarget()} onClick={() => void reviewUpgrade(upgradeTarget())}>
          {pending() === "upgrade-quote" ? detailCopy().calculating : detailCopy().reviewUpgrade}
        </Button>
      </div>
    </div>
  );
  const freeStopped = () => instance()?.planCode === "free" && instance()?.billingStatus === "suspended";
  const billingBlocked = () => instance()?.billingStatus === "suspended" || instance()?.billingStatus === "cancelled";
  const domainLimitReached = () => (payload()?.domains?.length || 0) >= 10;
  const storageAddonBlocks = () => Number(instance()?.storageAddonBlocks || 0);
  const storageAddonGb = () => storageAddonBlocks() * 30;
  const currentStorageGb = () => Number(instance()?.diskGb || 0) + storageAddonGb();
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const apps = (): any[] => payload()?.apps || [];
  const usedDiskGb = () => Number(latest()?.diskUsedBytes || 0) / 1024 ** 3;
  const appResources = () => ({
    ramMb: Number(instance()?.ramMb || 0),
    diskGb: currentStorageGb(),
    freeDiskGb: usedDiskGb() > 0 ? Math.max(0, currentStorageGb() - usedDiskGb()) : null,
  });
  const chosenApp = () => findApp(appChoice());
  const chosenSelectable = () => {
    const app = chosenApp();
    return Boolean(app && isAppSelectable(app.slug, appResources(), instance()?.distribution));
  };
  const planPrice = () => Number(currentPlan()?.price ?? instance()?.planPrice ?? 0);
  const currentMonthlyPrice = () => managedMonthlyPrice(planPrice(), instance()?.managed) + storageAddonBlocks() + backupsPerMonth();
  /** What backups add to each month of the next renewals; 0 when they are off. */
  const backupsPerMonth = () => Number(instance()?.backupMonthlyPrice || 0);
  const trafficUsed = () => Number(payload()?.traffic?.rxBytes || 0) + Number(payload()?.traffic?.txBytes || 0);
  const trafficQuota = () => Math.max(1, Number(payload()?.traffic?.quotaBytes || 0));
  const trafficPercent = () => Math.min(100, (trafficUsed() / trafficQuota()) * 100);
  // Upgrade notice: disk or monthly traffic at 80% or more, or traffic blocked.
  const trafficBlocked = () => instance()?.trafficStatus === "blocked";
  const nextPlan = () => (showUpgradeRow() ? availableUpgrades()[0] : undefined);
  const limitsReached = () => {
    const disk = Math.min(100, Math.floor((usedDiskGb() / Math.max(1, currentStorageGb())) * 100));
    const traffic = Math.floor(trafficPercent());
    return [
      ...(trafficBlocked() ? [detailCopy().trafficQuota] : traffic >= 80 ? [interpolateInstance(misc().almostFullTraffic, { percent: traffic })] : []),
      ...(disk >= 80 ? [interpolateInstance(misc().almostFullDisk, { percent: disk })] : []),
    ];
  };
  const nextPlanLabel = () => {
    const plan = nextPlan();
    if (!plan) return undefined;
    if (pending() === "upgrade-quote") return detailCopy().calculating;
    const price = managedMonthlyPrice(plan.price, instance().managed);
    return instance().planCode === "free" ? interpolateInstance(misc().upgradeFor, { price }) : `${plan.name} - $${price.toFixed(2)}/mo`;
  };
  const showLimitNotice = () => !billingBlocked() && (trafficBlocked() || (limitsReached().length > 0 && Boolean(nextPlan())));
  const retryable = () => status() === "failed" && ["failed", "refunded"].includes(instance()?.orderStatus);
  // A refunded order is charged again; a free server never was.
  const retryCharges = () => retryable() && Boolean(instance()?.compensatedAt) && !instance()?.freeUpgrade;
  const billingTagStatus = () =>
    instance()?.billingStatus === "active" ? "running" : instance()?.billingStatus === "past_due" || instance()?.billingStatus === "cancellation_scheduled" ? "stopped" : "failed";
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const allEvents = (): any[] => {
    const events = payload()?.events || [];
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    return [...events, ...extraEvents().filter((event: any) => !events.some((known: any) => known.id === event.id))];
  };
  const hiddenActions = () => <span class="cds--visually-hidden">{detailCopy().actions}</span>;
  const chartEmpty = () => <p class="kd-chart-empty">{detailCopy().chartEmpty}</p>;

  const overviewPanel = () => (
    <>
      <div class="kd-kpis">
        <Kpi icon={<Icon icon={Chip20} size={20} />} label="CPU" value={`${Number(latest()?.cpuPercent || 0).toFixed(1)}%`} meta={`${instance().vcpu} vCPU`} />
        <Kpi
          icon={<Icon icon={Meter20} size={20} />}
          label={say("Memory")}
          value={bytes(latest()?.memoryUsedBytes || 0)}
          meta={`/ ${bytes(latest()?.memoryTotalBytes || instance().ramMb * 1024 ** 2)}`}
        />
        <Kpi icon={<Icon icon={DataBase20} size={20} />} label={say("Disk")} value={bytes(latest()?.diskUsedBytes || 0)} meta={`/ ${currentStorageGb()} GB`} />
        <Kpi
          icon={<Icon icon={Network20} size={20} />}
          label={detailCopy().traffic}
          value={`↓ ${bytes(latest()?.networkRxBps || 0, true)}`}
          meta={`↑ ${bytes(latest()?.networkTxBps || 0, true)}`}
        />
      </div>

      <Panel
        title={detailCopy().monthlyTraffic}
        description={interpolateInstance(detailCopy().cycleEnds, { date: new Date(payload().traffic.periodEnd).toLocaleDateString() })}
        aside={
          <strong>
            {bytes(trafficUsed())} / {bytes(trafficQuota())}
          </strong>
        }
      >
        <ProgressBar
          label={`${detailCopy().monthlyTraffic} ${detailCopy().used}`}
          hideLabel
          value={trafficPercent()}
          max={100}
          status={trafficPercent() >= 100 ? "error" : "active"}
          helperText={`${detailCopy().downloaded} ${bytes(Number(payload().traffic.rxBytes || 0))}, ${detailCopy().uploaded} ${bytes(Number(payload().traffic.txBytes || 0))}, ${trafficPercent().toFixed(1)}% ${detailCopy().used}`}
        />
      </Panel>

      <div class="kd-split">
        <Panel
          title={misc().cpuMemoryChart}
          aside={
            <Select data-kh-track="instance_details.time_range"
              id="metrics-range"
              label={misc().timeRange}
              hideLabel
              size="sm"
              value={range()}
              onChange={(value) => setRange(value as "1h" | "6h" | "24h")}
              options={[
                { value: "1h", text: misc().range1h },
                { value: "6h", text: misc().range6h },
                { value: "24h", text: misc().range24h },
              ]}
            />
          }
        >
          <div class="kd-chart" aria-label={say("CPU and memory usage chart")}>
            <Show when={chart().length} fallback={chartEmpty()}>
              <LineChart
                data={chart()}
                domain={[0, 100]}
                unit="%"
                series={[
                  { key: "cpu", name: "CPU", color: "var(--cds-support-success)" },
                  { key: "memory", name: "Memory", color: "var(--cds-link-primary)" },
                ]}
              />
            </Show>
          </div>
        </Panel>
        <Panel title={detailCopy().runtime}>
          <dl class="kd-dl">
            {row(detailCopy().uptime, uptime(latest()?.uptimeSeconds || 0, misc().notRunning))}
            {row(detailCopy().processes, latest()?.processes || 0)}
            {row(detailCopy().status, <StatusTag status={status()} />)}
          </dl>
        </Panel>
      </div>

      <div class="kd-split">
        <Panel title={misc().networkThroughput} aside={bytes(latest()?.networkRxBps || 0, true)}>
          <div class="kd-chart" aria-label={misc().networkThroughput}>
            <Show when={chart().length} fallback={chartEmpty()}>
              <LineChart
                data={chart()}
                yWidth={64}
                format={(value) => bytes(value, true)}
                series={[
                  { key: "rx", name: misc().networkDown, color: "var(--cds-link-primary)" },
                  { key: "tx", name: misc().networkUp, color: "var(--cds-support-success)" },
                ]}
              />
            </Show>
          </div>
        </Panel>
        <Panel title={detailCopy().uptime} aside={uptime(latest()?.uptimeSeconds || 0, misc().notRunning)}>
          <div class="kd-chart" aria-label={detailCopy().uptime}>
            <Show when={chart().length} fallback={chartEmpty()}>
              <LineChart data={chart()} unit="h" series={[{ key: "uptimeHours", name: detailCopy().uptime, color: "var(--cds-link-primary)", step: true }]} />
            </Show>
          </div>
        </Panel>
      </div>
    </>
  );

  /** What an SSH app asks for. */
  const loginDetails = () => {
    const { sshHost, sshPort, ipv4 } = instance();
    const address = sshHost || ipv4;
    return [
      ...(address ? [{ label: detailCopy().sharedIpv4, value: String(address) }] : []),
      ...(sshPort
        ? [
            { label: say("Port"), value: String(sshPort) },
            { label: say("User"), value: "root" },
          ]
        : []),
    ];
  };
  /** Public ports of the server: SSH, the same number on UDP (not on databases), then the range of a paid plan. */
  const ports = (): { number: string; protocols: string[]; use: string }[] => {
    const { sshPort, extraPorts, planCode } = instance();
    return [
      ...(sshPort ? [{ number: String(sshPort), protocols: ["TCP"], use: "SSH" }] : []),
      ...(sshPort && !String(planCode).startsWith("db") ? [{ number: String(sshPort), protocols: ["UDP"], use: detailCopy().portServices }] : []),
      ...(extraPorts
        ? [{ number: `${extraPorts.start}-${extraPorts.end}`, protocols: ["TCP", "UDP"], use: interpolateInstance(detailCopy().portExtra, { count: extraPorts.count }) }]
        : []),
    ];
  };

  const accessPanel = () => (
    <>
      <div class={ports().length ? "kd-halves kd-access" : "kd-access"}>
        <Panel title={detailCopy().sshConnect} description={instance().sshPort ? detailCopy().sshConnectHelp : ssh()}>
          <Show when={instance().sshPort}>
            <CodeSnippet data-kh-notrack type="single" copyLabel={detailCopy().sshCommand} feedback={say("Copied")} class="kd-snippet" code={ssh()} />
          </Show>
          <ul class="kd-copy-rows">
            <For each={loginDetails()}>
              {(item) => (
                <li>
                  <span class="kd-copy-rows__label">{item.label}</span>
                  <code dir="ltr">{item.value}</code>
                  <CopyButton data-kh-notrack text={item.value} label={`${say("Copy")}: ${item.label}`} feedback={say("Copied")} />
                </li>
              )}
            </For>
          </ul>
          <Show when={status() === "running" && !billingBlocked()}>
            <div>
              <Button data-kh-notrack kind="tertiary" size="md" icon={Password16} disabled={busy()} onClick={() => setRootPasswordOpen(true)}>
                {detailCopy().changeRoot}
              </Button>
            </div>
          </Show>
        </Panel>
        <Show when={ports().length}>
          <Panel title={detailCopy().yourPorts} description={detailCopy().extraPortsHelp}>
            <ul class="kd-copy-rows kd-copy-rows--ports">
              <For each={ports()}>
                {(port) => (
                  <li>
                    <span class="kd-port">
                      <code dir="ltr">{port.number}</code>
                      <span class="kd-port__use">{port.use}</span>
                    </span>
                    <span class="kd-port__protocols">
                      <For each={port.protocols}>
                        {(protocol) => (
                          <Tag size="sm" type="blue">
                            {protocol}
                          </Tag>
                        )}
                      </For>
                    </span>
                    <CopyButton data-kh-notrack text={port.number} label={`${say("Copy")}: ${port.protocols.join(" + ")} ${port.number}`} feedback={say("Copied")} />
                  </li>
                )}
              </For>
            </ul>
            <Show when={instance().extraPorts}>
              {(range) => (
                <p class="kd-muted">
                  {interpolateInstance(detailCopy().portExample, { port: range().start, address: `\u2066${instance().sshHost}:${range().start}\u2069` })}
                </p>
              )}
            </Show>
            <Show when={instance().planCode === "free"}>
              <p class="kd-muted">{detailCopy().extraPortsFree}</p>
            </Show>
          </Panel>
        </Show>
      </div>
      <Panel title={misc().sshKeysTitle} description={misc().sshKeysHelp} aside={`${sshKeys()?.length ?? 0} / 20`}>
        <Show when={status() === "running"} fallback={<p>{misc().sshKeysNeedRunning}</p>}>
          <form
            class="kd-form-row"
            onSubmit={(event) => {
              event.preventDefault();
              void addSshKey();
            }}
          >
            <TextArea
              id="ssh-key-input"
              label={misc().sshKeyLabel}
              placeholder="ssh-ed25519 AAAA… name@host"
              rows={2}
              maxLength={1024}
              value={sshKeyInput()}
              onValue={setSshKeyInput}
              disabled={busy() || billingBlocked()}
            />
            <Button data-kh-track="instance_details.add_ssh_key" type="submit" kind="primary" size="md" disabled={busy() || billingBlocked() || !sshKeyInput().trim()}>
              {pending() === "ssh-key-add" ? detailCopy().working : misc().addSshKey}
            </Button>
          </form>
          <SimpleTable
            label={misc().sshKeysTitle}
            columns={[
              { key: "type", header: misc().sshKeyType },
              { key: "fingerprint", header: misc().sshKeyFingerprint },
              { key: "comment", header: misc().sshKeyComment },
              { key: "actions", header: hiddenActions(), align: "end" },
            ]}
            rows={(sshKeys() || []).map((key) => ({
              id: key.fingerprint,
              cells: {
                type: key.type,
                fingerprint: <code>{key.fingerprint}</code>,
                comment: key.comment,
                actions: (
                  <Button data-kh-notrack
                    kind="ghost"
                    size="sm"
                    iconOnly
                    align="left"
                    icon={TrashCan16}
                    label={misc().removeSshKey}
                    disabled={busy() || billingBlocked()}
                    onClick={() =>
                      setConfirm({
                        kind: "ssh-key-delete",
                        value: key.fingerprint,
                        title: misc().removeSshKey,
                        description: interpolateInstance(misc().removeSshKeyHelp, { fingerprint: key.fingerprint }),
                      })
                    }
                  />
                ),
              },
            }))}
            empty={misc().noSshKeys}
          />
        </Show>
      </Panel>
      <Panel title={say("Your server")}>
        <dl class="kd-facts kd-facts--three">
          <Fact label={detailCopy().plan}>{instance().planName}</Fact>
          <Fact label={detailCopy().resources}>
            <bdi>{`${instance().vcpu} vCPU, ${instance().ramMb} MB RAM, ${instance().diskGb} GB SSD`}</bdi>
          </Fact>
          <Fact label={detailCopy().traffic}>
            <bdi>{`${instance().trafficTb < 1 ? `${Math.round(instance().trafficTb * 1000)} GB` : `${instance().trafficTb} TB`}, ${instance().bandwidthMbit} Mbit/s`}</bdi>
          </Fact>
          <Fact label={detailCopy().sharedIpv6}>
            <code dir="ltr">{instance().ipv6 || "-"}</code>
          </Fact>
          <Show when={(instance() as { hostName?: string }).hostName}>{(name) => <Fact label={currentHostsCopy().serverLocation}>{name()}</Fact>}</Show>
          <Fact label={detailCopy().renews}>{new Date(instance().renewsAt).toLocaleDateString()}</Fact>
        </dl>
      </Panel>
    </>
  );

  const domainSubmitLabel = () =>
    pending() === "domain-add"
      ? detailCopy().configuring
      : pending() === "domain-edit"
        ? detailCopy().saveRouting
        : editingDomainId()
          ? detailCopy().saveRouting
          : detailCopy().addDomain;

  const domainsPanel = () => (
    <Panel
      title={
        <>
          <Icon icon={Earth20} size={20} /> {detailCopy().webDomains}
        </>
      }
      description={detailCopy().webDomainDescription}
      aside={`${payload().domains?.length || 0} / 10`}
    >
      <section class="kd-domain-add" aria-labelledby="web-domain-add-title">
        <p class="kd-domain-add__title" id="web-domain-add-title">
          {appsCopy().addAddressTitle}
        </p>
        <Show when={!editingDomainId()}>
          <div class="kd-domain-mode">
            <OwnDomainOnly copy={appsCopy()} />
            <OwnDomainSteps copy={appsCopy()} ip={instance().sshHost || ""} lastStep={appsCopy().ownStep3Domains} />
            <DomainDnsField
              id="web-domain"
              copy={appsCopy()}
              domain={domainName()}
              onDomainChange={setDomainName}
              dns={webDns}
              disabled={busy() || billingBlocked()}
              label={appsCopy().ownDomainLabel}
            />
          </div>
        </Show>
        <form
          class="kd-form-row kd-domain-add__form"
          onSubmit={(event) => {
            event.preventDefault();
            void addDomain();
          }}
        >
          <NumberInput
            id="web-domain-port"
            label={appsCopy().appPort}
            helper={appsCopy().appPortHelp}
            placeholder="3000"
            min={1}
            max={65535}
            value={domainPort() ?? ""}
            onValue={(value) => {
              const port = Number(value);
              setDomainPort(value === "" || !Number.isInteger(port) || port < 1 || port > 65535 ? null : port);
            }}
            disabled={busy() || billingBlocked()}
            required
          />
          <Button data-kh-track="instance_details.save_domain"
            type="submit"
            icon={Earth16}
            disabled={
              busy() || billingBlocked() || !domainPort() || (!editingDomainId() && domainLimitReached()) || (!editingDomainId() && !webDns.verified(domainName()))
            }
          >
            {domainSubmitLabel()}
          </Button>
          <Show when={editingDomainId()}>
            <Button data-kh-track="instance_details.cancel_button"
              type="button"
              kind="secondary"
              onClick={() => {
                setEditingDomainId(null);
                setDomainName("");
                setDomainPort(null);
              }}
              disabled={busy()}
            >
              {detailCopy().cancelButton}
            </Button>
          </Show>
          <p class="kd-domain-add__help" aria-hidden="true">
            {appsCopy().appPortHelp}
          </p>
        </form>
      </section>

      <SimpleTable
        label={detailCopy().webDomains}
        columns={[
          { key: "domain", header: detailCopy().domain },
          { key: "port", header: detailCopy().internalPort },
          { key: "status", header: detailCopy().status },
          { key: "certificate", header: misc().certificate },
          { key: "actions", header: hiddenActions(), align: "end" },
        ]}
        // eslint-disable-next-line @typescript-eslint/no-explicit-any
        rows={(payload().domains || []).map((domain: any) => ({
          id: domain.id,
          cells: {
            domain: (
              <div class="kd-cell-stack">
                <CarbonLink data-kh-notrack href={`https://${domain.domain}`} target="_blank" rel="noreferrer" icon={Launch16}>
                  {domain.domain}
                </CarbonLink>
                <Show when={domain.appOwned || domain.generated}>
                  <span>
                    <Tag size="sm" type={domain.appOwned ? "purple" : "blue"}>
                      {domain.appOwned ? appsCopy().appRouteTag : appsCopy().freeSubdomainTag}
                    </Tag>
                    <Show when={domain.appOwned}>
                      <span> {appsCopy().appRouteHelp}</span>
                    </Show>
                  </span>
                </Show>
                <Show when={domain.errorMessage}>
                  <span class="kd-error-text">{sayServer(domain.errorMessage)}</span>
                </Show>
              </div>
            ),
            port: (
              <Show when={inlinePortId() === domain.id} fallback={domain.targetPort}>
                <div class="kd-row-actions">
                  <NumberInput
                    id={`domain-port-${domain.id}`}
                    label={detailCopy().internalPort}
                    hideLabel
                    size="sm"
                    min={1}
                    max={65535}
                    value={inlinePort()}
                    onValue={(value) => setInlinePort(Number(value))}
                    disabled={busy()}
                  />
                  <Button data-kh-track="instance_details.save_port"
                    kind="ghost"
                    size="sm"
                    iconOnly
                    align="left"
                    icon={Checkmark16}
                    label={misc().savePort}
                    disabled={busy() || !Number.isInteger(inlinePort()) || inlinePort() < 1 || inlinePort() > 65535}
                    onClick={() => void saveDomainPort(domain.id)}
                  />
                  <Button data-kh-track="instance_details.cancel_button_2" kind="ghost" size="sm" iconOnly align="left" icon={Close16} label={detailCopy().cancelButton} disabled={busy()} onClick={() => setInlinePortId(null)} />
                </div>
              </Show>
            ),
            certificate: (
              <div class="kd-cell-stack">
                <StatusDot tone={domain.certificateName && domain.activatedAt ? "positive" : "neutral"}>
                  {domain.certificateName && domain.activatedAt ? misc().certIssued : misc().certPending}
                </StatusDot>
                <Show when={domain.certificateName}>
                  <span>{domain.certificateName}</span>
                </Show>
                <Show when={domain.activatedAt}>
                  <span>{interpolateInstance(misc().activatedOn, { date: new Date(domain.activatedAt).toLocaleString() })}</span>
                </Show>
              </div>
            ),
            status: <StatusTag status={domain.status === "active" ? "running" : domain.status === "failed" ? "failed" : "stopped"} label={domain.status} />,
            actions: domain.appOwned ? null : (
              <div class="kd-row-actions">
                <Show when={domain.status === "failed"}>
                  <Button data-kh-track="instance_details.retry" kind="ghost" size="sm" icon={Renew16} disabled={busy()} onClick={() => retryDomain(domain)}>
                    {detailCopy().retry}
                  </Button>
                </Show>
                <Show when={domain.status === "active"}>
                  <Button data-kh-track="instance_details.edit_port"
                    kind="ghost"
                    size="sm"
                    icon={Edit16}
                    disabled={busy() || billingBlocked()}
                    onClick={() => {
                      setInlinePortId(domain.id);
                      setInlinePort(domain.targetPort);
                    }}
                  >
                    {misc().editPort}
                  </Button>
                </Show>
                <Button data-kh-track="instance_details.remove_domain"
                  kind="ghost"
                  size="sm"
                  iconOnly
                  align="left"
                  icon={TrashCan16}
                  label={detailCopy().removeDomain}
                  disabled={busy()}
                  onClick={() =>
                    setConfirm({
                      kind: "domain-delete",
                      value: domain.id,
                      title: detailCopy().removeDomain,
                      description: interpolateInstance(detailCopy().removeDomainHelp, { domain: domain.domain }),
                    })
                  }
                />
              </div>
            ),
          },
        }))}
        empty={detailCopy().noDomains}
      />
    </Panel>
  );

  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const appStatusLabel = (app: any) =>
    app.status === "installed"
      ? appsCopy().installed
      : app.status === "failed"
        ? appsCopy().failed
        : app.status === "uninstalling"
          ? appsCopy().uninstalling
          : app.status === "moving"
            ? appsCopy().moving
            : app.status === "installing"
              ? appsCopy().installing
              : appsCopy().queued;

  const appsPanel = () => (
    <Panel
      title={
        <>
          <Icon icon={Application20} size={20} /> {appsCopy().panelTitle}
        </>
      }
      description={appsCopy().panelDescriptionOwn}
      aside={
        <Button data-kh-track="instance_details.install_app"
          size="sm"
          icon={Application16}
          disabled={busy() || billingBlocked() || status() !== "running" || apps().length >= 5}
          onClick={() => {
            setAppChoice(null);
            setAppDomain("");
            appDns.reset();
            setAppStep(1);
            setAppPickerOpen(true);
          }}
        >
          {appsCopy().installApp}
        </Button>
      }
    >
      <Show when={status() !== "running"}>
        <InlineNotification kind="info" lowContrast hideCloseButton title={appsCopy().tabApps} subtitle={appsCopy().appsNeedRunning} />
      </Show>
      <Show when={apps().some((app) => app.status === "moving")}>
        <InlineNotification kind="info" lowContrast hideCloseButton title={appsCopy().moving} subtitle={appsCopy().movingHelp} />
      </Show>
      <Show when={apps().some((app) => app.status === "queued" || app.status === "installing")}>
        <InlineNotification kind="info" lowContrast hideCloseButton title={appsCopy().installing} subtitle={appsCopy().installHelp} />
      </Show>
      <div class="kd-apps-table">
        <SimpleTable
          label={appsCopy().panelTitle}
          columns={[
            { key: "app", header: appsCopy().summaryApp },
            { key: "address", header: appsCopy().address },
            { key: "status", header: appsCopy().status },
            { key: "actions", header: hiddenActions(), align: "end" },
          ]}
          rows={apps().map((app) => {
            const catalog = findApp(app.slug);
            const name = catalog?.name || app.slug;
            const working = app.status === "queued" || app.status === "installing" || app.status === "uninstalling" || app.status === "moving";
            const live = app.status === "installed" || app.status === "moving";
            return {
              id: app.id,
              cells: {
                app: (
                  <div class="kd-app-cell">
                    <AppLogo slug={app.slug} name={name} />
                    <div class="kd-cell-stack">
                      <strong>{name}</strong>
                      <Show when={catalog}>{(entry) => <span>{interpolateApps(appsCopy().byProvider, { provider: entry().provider })}</span>}</Show>
                      <span>
                        {interpolateApps(appsCopy().version, { version: app.version })}
                        {catalog ? `, ${interpolateApps(appsCopy().disk, { size: formatDisk(catalog.diskGb) })}` : ""}
                      </span>
                    </div>
                  </div>
                ),
                address: (
                  <div class="kd-cell-stack">
                    <Show when={live} fallback={<span>{app.domain}</span>}>
                      <CarbonLink data-kh-track="instance_details.domain" href={`https://${app.domain}`} target="_blank" rel="noreferrer" icon={Launch16}>
                        {app.domain}
                      </CarbonLink>
                    </Show>
                    <Show when={app.status === "moving" && app.pendingDomain}>
                      <span class="kd-app-moving-to">
                        <Icon icon={ChevronRight14} size={14} />
                        {interpolateApps(appsCopy().movingTo, { domain: app.pendingDomain })}
                      </span>
                    </Show>
                    <span>
                      {detailCopy().internalPort}: {app.port}
                    </span>
                    <Show when={live}>
                      <Button data-kh-track="instance_details.change_address"
                        kind="ghost"
                        size="sm"
                        icon={Edit16}
                        class="kd-app-address-change"
                        disabled={busy() || working || billingBlocked() || status() !== "running"}
                        onClick={() => openMoveDialog(app, name)}
                      >
                        {appsCopy().changeAddress}
                      </Button>
                    </Show>
                  </div>
                ),
                status: (
                  <div class="kd-cell-stack">
                    <StatusTag status={app.status === "installed" ? "running" : app.status === "failed" ? "failed" : "deploying"} label={appStatusLabel(app)} />
                    <Show when={app.status === "queued" && status() !== "running"}>
                      <span>{appsCopy().waitingForServer}</span>
                    </Show>
                    <Show when={app.errorMessage}>
                      <span class="kd-error-text kd-app-error">{sayServer(app.errorMessage)}</span>
                    </Show>
                  </div>
                ),
                actions: (
                  <div class="kh-app-row-actions">
                    <Show when={live}>
                      <Button data-kh-notrack kind="ghost" size="sm" icon={Launch16} href={`https://${app.domain}`} target="_blank" rel="noreferrer">
                        {appsCopy().openApp}
                      </Button>
                      <Button data-kh-notrack kind="ghost" size="sm" icon={Login16} disabled={busy() || working || status() !== "running"} onClick={() => void showCredentials(app.id, name)}>
                        {appsCopy().signIn}
                      </Button>
                    </Show>
                    <Show when={app.status === "failed"}>
                      <Button data-kh-track="instance_details.retry_2" kind="ghost" size="sm" icon={Renew16} disabled={busy() || billingBlocked()} onClick={() => void retryApp(app.id)}>
                        {appsCopy().retry}
                      </Button>
                    </Show>
                    <Button data-kh-track="instance_details.uninstall"
                      kind="ghost"
                      size="sm"
                      iconOnly
                      align="left"
                      icon={TrashCan16}
                      label={appsCopy().uninstall}
                      disabled={busy() || working}
                      onClick={() =>
                        setConfirm({
                          kind: "app-uninstall",
                          value: app.id,
                          title: interpolateApps(appsCopy().uninstallTitle, { app: name }),
                          description: interpolateApps(appsCopy().uninstallHelp, { app: name, domain: app.domain }),
                        })
                      }
                    />
                  </div>
                ),
              },
            };
          })}
          empty={appsCopy().noApps}
        />
      </div>
    </Panel>
  );

  const snapshotsFull = () => payload().snapshots.length >= instance().snapshots;
  const snapshotsPanel = () => (
    <Panel title={detailCopy().snapshots} aside={`${payload().snapshots.length} / ${instance().snapshots}`}>
      <form
        class="kd-form-row kd-form-row--helper"
        onSubmit={(event) => {
          event.preventDefault();
          void createSnapshot();
        }}
      >
        <TextInput
          id="snapshot-name"
          label={detailCopy().snapshotName}
          helper={detailCopy().snapshotHelp}
          value={snapshotName()}
          onValue={(value) => setSnapshotName(value.toLowerCase())}
          pattern="[a-z0-9][a-z0-9-]{0,47}"
          maxLength={48}
          placeholder="before-nginx-update"
          disabled={busy() || snapshotsFull()}
          required
        />
        <Button data-kh-track="instance_details.create_snapshot" type="submit" size="md" icon={Camera16} disabled={busy() || snapshotsFull()}>
          {pending() === "snapshot-create" ? detailCopy().working : detailCopy().createSnapshot}
        </Button>
      </form>
      <SimpleTable
        label={detailCopy().snapshots}
        columns={[
          { key: "name", header: detailCopy().name },
          { key: "created", header: detailCopy().created },
          { key: "actions", header: detailCopy().actions, align: "end" },
        ]}
        // eslint-disable-next-line @typescript-eslint/no-explicit-any
        rows={payload().snapshots.map((snapshot: any) => ({
          id: snapshot.name,
          cells: {
            name: <code>{snapshot.name}</code>,
            created: snapshot.createdAt ? new Date(snapshot.createdAt).toLocaleString() : "Unknown",
            actions: (
              <div class="kd-row-actions">
                <Button data-kh-track="instance_details.restore"
                  kind="ghost"
                  size="sm"
                  icon={Restart16}
                  disabled={busy()}
                  onClick={() =>
                    setConfirm({
                      kind: "snapshot-restore",
                      value: snapshot.name,
                      title: detailCopy().restoreSnapshotTitle,
                      description: interpolateInstance(detailCopy().restoreSnapshotHelp, { name: snapshot.name }),
                    })
                  }
                >
                  {detailCopy().restore}
                </Button>
                <Button data-kh-track="instance_details.delete"
                  kind="ghost"
                  size="sm"
                  iconOnly
                  align="left"
                  icon={TrashCan16}
                  label={detailCopy().delete}
                  disabled={busy()}
                  onClick={() =>
                    setConfirm({
                      kind: "snapshot-delete",
                      value: snapshot.name,
                      title: detailCopy().deleteSnapshotTitle,
                      description: interpolateInstance(detailCopy().deleteSnapshotHelp, { name: snapshot.name }),
                    })
                  }
                />
              </div>
            ),
          },
        }))}
        empty={detailCopy().noSnapshots}
      />
    </Panel>
  );

  const backupsPanel = () => (
    <BackupsPanel
      instanceId={id()}
      hostname={instance().hostname}
      busy={busy()}
      onMessage={setMessage}
      onError={setError}
      onChanged={() => void load(true)}
      onShow={() => setTab(SNAPSHOTS_TAB)}
    />
  );

  const periodTotal = (months: BillingMonths) => billingTotal(planPrice(), months, instance().managed) + (storageAddonBlocks() + backupsPerMonth()) * months;

  const billingPanel = () => (
    <Show
      when={instance().planCode !== "free"}
      fallback={
        <>
          <FreeVpsPanel
            inactiveSince={instance().billingStatus === "suspended" ? instance().suspendedAt : null}
            lastUsedAt={instance().lastUsedAt || null}
            deleteAt={instance().deleteAt || null}
            busy={busy()}
            reactivating={pending() === "reactivate"}
            onReactivate={() => void reactivate()}
          />
          <Show when={showUpgradeRow()}>
            <Panel title={detailCopy().upgradePlan}>{upgradeRow()}</Panel>
          </Show>
        </>
      }
    >
      <Panel
        title={detailCopy().subscription}
        description={detailCopy().prepaidBilling}
        aside={<StatusTag status={billingTagStatus()} label={String(instance().billingStatus).replaceAll("_", " ")} />}
      >
        <dl class="kd-dl">
          {row(detailCopy().currentPlan, `${instance().planName} ($${currentMonthlyPrice().toFixed(2)}/month)`)}
          {row("Storage", `${currentStorageGb()} GB${storageAddonGb() ? ` (${storageAddonGb()} GB add-on)` : ""}`)}
          {row(detailCopy().management, instance().managed ? "Managed LXC (+20%)" : "Self-managed")}
          {row(
            detailCopy().renewalPeriod,
            `${instance().billingMonths} month${instance().billingMonths > 1 ? "s" : ""} for $${periodTotal(instance().billingMonths).toFixed(2)}`,
          )}
          {row(detailCopy().nextRenewal, new Date(instance().renewsAt).toLocaleString())}
          <Show when={instance().planCode !== "free"}>{row(detailCopy().automaticRenewal, instance().autoRenew ? detailCopy().enabled : detailCopy().disabled)}</Show>
          <Show when={instance().graceEndsAt}>{row(detailCopy().gracePeriod, new Date(instance().graceEndsAt).toLocaleString())}</Show>
          <Show when={instance().deleteAt}>{row(detailCopy().permanentDeletion, new Date(instance().deleteAt).toLocaleString())}</Show>
        </dl>

        <Show when={instance().billingStatus === "active" && instance().autoRenew}>
          <div class="kd-action-row">
            <div>
              <h3>{detailCopy().renewalPeriod}</h3>
              <p>{detailCopy().renewalChangeHelp}</p>
            </div>
            <div class="kd-action-row__controls">
              <Select data-kh-track="instance_details.renewal_period"
                id="renewal-period"
                label={detailCopy().renewalPeriod}
                hideLabel
                value={String(renewalMonths())}
                onChange={(value) => setRenewalMonths(Number(value) as BillingMonths)}
                options={billingPeriods.map((period) => ({ value: String(period.months), text: `${monthsLabel(currentProvisionCopy(), period.months)} - $${periodTotal(period.months).toFixed(2)}` }))}
              />
              <Button data-kh-track="instance_details.save" icon={Calendar16} disabled={busy() || renewalMonths() === instance().billingMonths} onClick={() => void updateBillingPeriod()}>
                {pending() === "billing-period" ? detailCopy().saving : detailCopy().save}
              </Button>
            </div>
          </div>
        </Show>

        <Show when={instance().planCode !== "free" && instance().billingStatus === "active" && instance().autoRenew && storageAddonBlocks() < 10}>
          <div class="kd-action-row">
            <div>
              <h3>{misc().extraStorage}</h3>
              <p>{`${say("Current storage")}: ${currentStorageGb()} GB`}</p>
            </div>
            <div class="kd-action-row__controls">
              <Button data-kh-track="instance_details.review_30_gb" kind="tertiary" icon={DataBase16} disabled={busy()} onClick={() => void reviewStorageAddon().then(() => storageQuote() && setStorageStep(1))}>
                {pending() === "storage-quote" ? detailCopy().calculating : say("Review +30 GB")}
              </Button>
            </div>
          </div>
        </Show>

        <Show when={showUpgradeRow()}>{upgradeRow()}</Show>

        <div class="kd-action-row">
          <div>
            <h3>{detailCopy().cancellation}</h3>
            <p>
              {instance().billingStatus === "cancellation_scheduled"
                ? interpolateInstance(detailCopy().cancellationScheduledHelp, { date: new Date(instance().cancelAt).toLocaleDateString() })
                : detailCopy().cancellationHelp}
            </p>
          </div>
          <div class="kd-action-row__controls">
            <Show
              when={instance().billingStatus === "cancellation_scheduled"}
              fallback={
                <Show when={!billingBlocked()}>
                  <Button data-kh-track="instance_details.schedule_cancellation"
                    kind="danger--tertiary"
                    disabled={busy()}
                    onClick={() =>
                      setConfirm({
                        kind: "subscription",
                        value: "schedule_cancel",
                        title: detailCopy().scheduleCancellationTitle,
                        description: interpolateInstance(detailCopy().scheduleCancellationHelp, { date: new Date(instance().renewsAt).toLocaleString() }),
                      })
                    }
                  >
                    {detailCopy().scheduleCancellation}
                  </Button>
                </Show>
              }
            >
              <Button data-kh-track="instance_details.keep_server" kind="tertiary" icon={Calendar16} disabled={busy()} onClick={() => void updateSubscription("resume")}>
                {detailCopy().keepServer}
              </Button>
            </Show>
          </div>
        </div>
      </Panel>
    </Show>
  );

  const rescuePanel = () => (
    <Show when={payload()?.rescue?.available}>
      <Panel title={say("Rescue mode")}>
        <div class="kd-action-row kd-action-row--first">
          <div>
            <p>{say("If your server does not start or you cannot reach it, rescue mode stops it and opens its disk in a small temporary system. You repair your files in the web terminal. Rescue mode ends by itself after 4 hours and your server starts again.")}</p>
          </div>
          <div class="kd-action-row__controls">
            <Show
              when={rescueState()}
              fallback={
                <Button data-kh-track="instance_details.start_rescue"
                  kind="tertiary"
                  icon={Tools16}
                  disabled={busy() || billingBlocked()}
                  onClick={() =>
                    setConfirm({
                      kind: "rescue",
                      value: "start",
                      title: say("Start rescue mode"),
                      description: say("Your server stops now. Its websites and services stay offline until you leave rescue mode."),
                    })
                  }
                >
                  {say("Start rescue mode")}
                </Button>
              }
            >
              <Button data-kh-track="instance_details.leave_rescue" kind="tertiary" icon={Play16} disabled={busy() || rescueMoving()} onClick={() => void changeRescue(false)}>
                {say("Leave rescue mode")}
              </Button>
            </Show>
          </div>
        </div>
      </Panel>
    </Show>
  );

  const settingsPanel = () => (
    <>
      {rescuePanel()}
      <Panel title={ui().dangerZone} class="kd-panel--danger">
        <div class="kd-action-row kd-action-row--first">
          <div>
            <h3>{detailCopy().reinstall}</h3>
            <p>{detailCopy().reinstallHelp}</p>
          </div>
          <div class="kd-action-row__controls">
            <Button data-kh-track="instance_details.reinstall_os"
              kind="danger"
              icon={Reset16}
              disabled={busy() || status() === "deploying" || billingBlocked()}
              onClick={() => {
                const current = distributions.some((distribution) => distribution.name === instance().distribution)
                  ? instance().distribution
                  : distributions.find((distribution) => distribution.support === "Recommended")?.name || distributions[0].name;
                setReinstallDistro(current);
                setReinstallOpen(true);
              }}
            >
              {detailCopy().reinstallOs}
            </Button>
          </div>
        </div>
      </Panel>
    </>
  );

  const activityPanel = () => (
    <Panel title={detailCopy().recentActivity}>
      <SimpleTable
        label={detailCopy().recentActivity}
        columns={[
          { key: "time", header: detailCopy().time },
          { key: "event", header: detailCopy().event },
          { key: "level", header: detailCopy().level },
        ]}
        rows={allEvents().map((event) => ({
          id: String(event.id),
          cells: { time: new Date(event.createdAt).toLocaleString(), event: sayServer(event.message), level: event.level },
        }))}
        empty={detailCopy().noActivity}
      />
      <Show when={nextEventsCursor()}>
        <Button data-kh-track="instance_details.load_more" kind="tertiary" size="sm" disabled={pending() === "events-more"} onClick={() => void loadMoreEvents()}>
          {pending() === "events-more" ? detailCopy().working : misc().loadMore}
        </Button>
      </Show>
    </Panel>
  );

  const confirmPrimaryText = () => {
    const kind = confirm()?.kind;
    if (pending()) return detailCopy().working;
    if (kind === "rescue") return say("Start rescue mode");
    if (kind === "snapshot-restore") return detailCopy().restoreSnapshot;
    if (kind === "subscription") return detailCopy().scheduleCancellation;
    if (kind === "domain-delete") return detailCopy().removeDomain;
    if (kind === "ssh-key-delete") return misc().removeSshKey;
    if (kind === "app-uninstall") return appsCopy().uninstall;
    return detailCopy().confirm;
  };

  const confirmSubmit = () => {
    const current = confirm();
    if (current?.kind === "action") void runAction(current.value);
    else if (current?.kind === "rescue") void changeRescue(true);
    else if (current?.kind === "snapshot-delete") void deleteSnapshot(current.value);
    else if (current?.kind === "snapshot-restore") void restoreSnapshot(current.value);
    else if (current?.kind === "subscription") void updateSubscription("schedule_cancel");
    else if (current?.kind === "domain-delete") void deleteDomain(current.value);
    else if (current?.kind === "ssh-key-delete") void removeSshKey(current.value);
    else if (current?.kind === "app-uninstall") void uninstallApp(current.value);
  };

  const moveUpdate = (slug: string) => appAddressUpdate(slug);

  return (
    <Switch
      fallback={
        <>
          <PageHeader
            back={
              <PageBreadcrumb
                trail={[
                  { label: copy().instances, to: "/dashboard/instances" },
                  { label: instance().hostname },
                ]}
              />
            }
            title={instance().hostname}
            lead={
              <div class="kd-instance-meta">
                <Show when={rescueState()} fallback={<StatusTag status={status()} />}>
                  <StatusDot tone="caution">{say("Rescue mode")}</StatusDot>
                </Show>{" "}
                <span class="kd-meta">
                  <span class="kd-with-logo">
                    <CountryFlag country={instance().hostCountry || instance().region} />
                    {regionLabel(instance().region, instance().hostCountry, instance().hostContinent)}
                  </span>
                  <Show when={instance().distribution}>
                    <span class="kd-with-logo">
                      <OsLogo family={instance().distribution} size={20} />
                      {instance().distribution}
                    </span>
                  </Show>
                </span>
              </div>
            }
            actions={
              <div class="kd-toolbar" aria-label={detailCopy().controls} role="group">
                <Show when={rescueState()}>
                  <Show when={rescueState() === "active"}>
                    <Button data-kh-track="instance_details.rescue_terminal" size="md" href={`/dashboard/instances/${id()}/terminal`} icon={Terminal16}>
                      {detailCopy().terminal}
                    </Button>
                  </Show>
                  <Button data-kh-track="instance_details.leave_rescue_mode" size="md" kind="tertiary" icon={Play16} disabled={busy() || rescueMoving()} onClick={() => void changeRescue(false)}>
                    {say("Leave rescue mode")}
                  </Button>
                </Show>
                <Show when={!rescueState() && (status() === "stopped" || status() === "frozen")}>
                  <Button data-kh-track="instance_details.unfreeze" size="md" icon={Play16} disabled={busy() || (billingBlocked() && !freeStopped())} onClick={() => void (freeStopped() ? reactivate() : runAction("start"))}>
                    {status() === "frozen" ? detailCopy().unfreeze : detailCopy().start}
                  </Button>
                </Show>
                <Show when={!rescueState() && status() === "running" && !billingBlocked()}>
                  <Button data-kh-track="instance_details.terminal" size="md" href={`/dashboard/instances/${id()}/terminal`} icon={Terminal16}>
                    {detailCopy().terminal}
                  </Button>
                </Show>
                <Show when={!rescueState() && status() === "running"}>
                  <Button data-kh-track="instance_details.restart"
                    size="md"
                    kind="tertiary"
                    icon={Restart16}
                    disabled={busy() || billingBlocked()}
                    onClick={() => setConfirm({ kind: "action", value: "restart", title: detailCopy().restart, description: detailCopy().restartHelp })}
                  >
                    {detailCopy().restart}
                  </Button>
                  <Button data-kh-track="instance_details.freeze" size="md" kind="tertiary" icon={Pause16} disabled={busy() || billingBlocked()} onClick={() => void runAction("freeze")}>
                    {detailCopy().freeze}
                  </Button>
                </Show>
                <Show when={!rescueState() && (status() === "running" || status() === "frozen")}>
                  <Button data-kh-track="instance_details.stop"
                    size="md"
                    kind="danger--tertiary"
                    icon={Power16}
                    disabled={busy() || billingBlocked()}
                    onClick={() => setConfirm({ kind: "action", value: "stop", title: detailCopy().stop, description: detailCopy().stopHelp })}
                  >
                    {detailCopy().stop}
                  </Button>
                </Show>
                <Button data-kh-track="instance_details.refresh" size="md" kind="ghost" iconOnly align="bottom" icon={Renew16} label={detailCopy().refresh} disabled={busy()} onClick={() => void Promise.all([load(), loadMetrics()])} />
              </div>
            }
          />

          <FeedbackToasts message={message()} error={error()} onClearMessage={() => setMessage(null)} onClearError={() => setError(null)} />

          <Show when={instance().billingStatus === "past_due"}>
            <InlineNotification
              kind="warning"
              lowContrast
              hideCloseButton
              title={interpolateInstance(detailCopy().pastDue, { date: new Date(instance().graceEndsAt).toLocaleString() })}
            />
          </Show>
          <Show when={rescueState()}>
            <InlineNotification
              kind="warning"
              lowContrast
              hideCloseButton
              title={rescueState() === "starting" ? say("Rescue mode is starting") : rescueState() === "ending" ? say("Rescue mode is ending") : say("Your server is in rescue mode")}
              subtitle={
                rescueMoving()
                  ? say("This can take a few minutes. This page updates automatically.")
                  : say("Its disk is in /mnt/server in the web terminal. Rescue mode ends on {{date}} and your server starts again.", { date: rescueEnd() })
              }
            />
          </Show>
          <Show when={freeStopped()}>
            <ActionableNotification data-kh-track="instance_details.free_vps_inactive_help"
              kind="warning"
              role="status"
              lowContrast
              hideCloseButton
              inline
              title={misc().freeVpsInactiveHelp}
              subtitle={`${misc().freeVpsDeletedOn}: ${new Date(instance().deleteAt).toLocaleString()}`}
              actionLabel={pending() === "reactivate" ? misc().freeVpsReactivating : misc().freeVpsReactivate}
              onAction={() => {
                if (!busy()) void reactivate();
              }}
            />
          </Show>
          <Show when={instance().planCode !== "free" && instance().billingStatus === "suspended"}>
            <InlineNotification kind="error" lowContrast hideCloseButton title={interpolateInstance(detailCopy().suspended, { date: new Date(instance().deleteAt).toLocaleString() })} />
          </Show>
          <Show when={instance().billingStatus === "cancellation_scheduled"}>
            <InlineNotification
              kind="info"
              lowContrast
              hideCloseButton
              title={interpolateInstance(detailCopy().cancellation, { date: new Date(instance().cancelAt).toLocaleString() })}
            />
          </Show>
          <Show when={retryable()}>
            {/* Not a dialog: Carbon's default "alertdialog" role moved focus to the button on every
                render and trapped it, so the page could not be used with the keyboard. */}
            <ActionableNotification data-kh-track="instance_details.provisioning_failed"
              kind="error"
              role="status"
              lowContrast
              hideCloseButton
              inline
              title={detailCopy().provisioningFailed}
              subtitle={`${detailCopy().serverNotCreated} ${instance().compensatedAt ? say("The charge was returned to your balance.") : ""}`}
              actionLabel={pending() === "retry-provisioning" ? detailCopy().queue : retryCharges() ? say("Pay from balance and retry") : detailCopy().retryProvisioning}
              onAction={() => {
                if (!busy()) void retryProvisioning();
              }}
            />
          </Show>
          <Show when={showLimitNotice()}>
            <ActionableNotification data-kh-track="instance_details.traffic_notice"
              kind={trafficBlocked() ? "error" : "warning"}
              role="status"
              lowContrast
              hideCloseButton
              inline
              title={limitsReached().join(" · ")}
              subtitle={[
                trafficBlocked() ? interpolateInstance(detailCopy().networkLimited, { date: new Date(payload().traffic.periodEnd).toLocaleString() }) : "",
                nextPlan() ? interpolateInstance(misc().upgradeGives, { plan: nextPlan()!.name, ram: nextPlan()!.ram, disk: nextPlan()!.ssd, traffic: nextPlan()!.traffic }) : "",
              ]
                .filter(Boolean)
                .join(" ")}
              actionLabel={nextPlanLabel()}
              onAction={() => {
                if (!busy() && nextPlan()) void reviewUpgrade(nextPlan()!.code);
              }}
            />
          </Show>

          <Show when={settingUp()}>
            <Panel title={currentHostsCopy().setupTitle}>
              <div class="kd-stack" role="status">
                <p>{currentHostsCopy().setupHelp}</p>
                <SkeletonText width="100%" />
                <SkeletonText width="70%" />
              </div>
            </Panel>
          </Show>
          <Show when={!settingUp() && !retryable()}>
            <Tabs data-kh-track="instance_details.set_tab"
              label={instance().hostname}
              selected={tab()}
              onChange={setTab}
              class="kd-tabs"
              panelClass="kd-tabs-panel"
              tabs={[ui().tabOverview, ui().tabAccess, ui().tabDomains, appsCopy().tabApps, ui().tabSnapshots, ui().tabBilling, ui().tabSettings, ui().tabActivity]}
              panels={[overviewPanel(), accessPanel(), domainsPanel(), appsPanel(), <>{snapshotsPanel()}{backupsPanel()}</>, billingPanel(), settingsPanel(), activityPanel()]}
            />
          </Show>

          <Show when={rootPasswordOpen()}>
            <Modal data-kh-notrack
              heading={detailCopy().changePassword}
              primaryText={pending() === "root-password" ? detailCopy().working : detailCopy().changePassword}
              secondaryText={detailCopy().cancelButton}
              primaryDisabled={busy() || newRootPassword().length < 10 || newRootPassword() !== confirmRootPassword()}
              onClose={() => {
                if (!busy()) setRootPasswordOpen(false);
              }}
              onPrimary={() => void rotateRootPassword()}
              size="sm"
            >
              <p>{detailCopy().passwordHelp}</p>
              <div class="kd-modal-fields">
                <PasswordInput
                  id="new-root-password"
                  label={detailCopy().newPassword}
                  hideLabel
                  placeholder={detailCopy().newPassword}
                  leadingIcon={<Icon icon={Password16} size={16} />}
                  minLength={10}
                  maxLength={128}
                  value={newRootPassword()}
                  onValue={setNewRootPassword}
                  autocomplete="new-password"
                />
                <PasswordInput
                  id="confirm-root-password"
                  label={detailCopy().confirmPassword}
                  hideLabel
                  placeholder={detailCopy().confirmPassword}
                  leadingIcon={<Icon icon={Password16} size={16} />}
                  minLength={10}
                  maxLength={128}
                  value={confirmRootPassword()}
                  onValue={setConfirmRootPassword}
                  autocomplete="new-password"
                />
              </div>
            </Modal>
          </Show>

          <Show when={appPickerOpen()}>
            <Modal data-kh-track="instance_details.install_title"
              heading={appsCopy().installTitle}
              primaryText={
                appStep() === 1
                  ? appsCopy().nextChooseAddress
                  : pending() === "app-install"
                    ? detailCopy().working
                    : interpolateApps(appsCopy().installNamed, { app: chosenApp()?.name || "" })
              }
              secondaryText={appStep() === 1 ? detailCopy().cancelButton : appsCopy().backStep}
              primaryDisabled={busy() || !chosenSelectable() || (appStep() === 2 && !appDns.verified(appDomain()))}
              onClose={() => {
                if (!busy()) setAppPickerOpen(false);
              }}
              onSecondary={() => {
                if (busy()) return;
                if (appStep() === 2) setAppStep(1);
                else setAppPickerOpen(false);
              }}
              onPrimary={() => {
                if (appStep() === 1) setAppStep(2);
                else void installApp();
              }}
              size="lg"
              class="kd-app-picker-modal"
            >
              <ProgressIndicator data-kh-track="instance_details.install_step"
                class="kd-app-steps"
                steps={[appsCopy().stepChooseApp, appsCopy().stepChooseAddress]}
                current={appStep() - 1}
                spaceEqually
                canSelect={(index) => index === 0 || Boolean(chosenApp())}
                onSelect={(index) => {
                  if (busy()) return;
                  if (index === 0) setAppStep(1);
                  else if (chosenSelectable()) setAppStep(2);
                }}
              />
              <Show
                when={appStep() === 2}
                fallback={
                  <>
                    <p class="kd-modal-lead">{appsCopy().sectionHelp}</p>
                    <AppCatalogPicker
                      copy={appsCopy()}
                      value={appChoice()}
                      onChange={setAppChoice}
                      resources={appResources()}
                      distribution={instance().distribution}
                      showNone={false}
                      exclude={apps().map((app) => app.slug)}
                    />
                    <Show when={chosenSelectable() && chosenApp()}>
                      {(app) => (
                        <div class="kd-app-picker-choice">
                          <AppChoiceDetails app={app()} copy={appsCopy()} fit={appFit(app(), appResources())} />
                        </div>
                      )}
                    </Show>
                  </>
                }
              >
                <Show when={chosenApp()}>
                  {(app) => (
                    <>
                      <div class="kd-app-step-summary">
                        <Show when={appLogoUrl(app().slug)}>{(logo) => <img src={logo()} alt="" width={32} height={32} />}</Show>
                        <div>
                          <strong>{app().name}</strong>
                          <span>{interpolateApps(appsCopy().byProvider, { provider: app().provider })}</span>
                        </div>
                        <Button data-kh-track="instance_details.change_app" kind="ghost" size="sm" onClick={() => setAppStep(1)} disabled={busy()}>
                          {appsCopy().changeApp}
                        </Button>
                      </div>
                      <div class="kd-app-address">
                        <p class="kd-app-address__title">{appsCopy().appAddressTitle}</p>
                        <p class="kd-modal-lead">{interpolateApps(appsCopy().addressStepLead, { app: app().name })}</p>
                        <DomainChoice
                          idPrefix="app-install"
                          copy={appsCopy()}
                          domain={appDomain()}
                          onDomainChange={setAppDomain}
                          dns={appDns}
                          ip={instance().sshHost || ""}
                          ownLastStep={appsCopy().ownStep3App}
                          disabled={busy()}
                        />
                      </div>
                    </>
                  )}
                </Show>
              </Show>
            </Modal>
          </Show>

          <Show when={moveTarget()}>
            {(target) => (
              <Modal data-kh-track="instance_details.move_title"
                heading={interpolateApps(appsCopy().moveTitle, { app: target().name })}
                primaryText={pending()?.startsWith("app-move-") ? detailCopy().working : appsCopy().changeAddress}
                secondaryText={detailCopy().cancelButton}
                primaryDisabled={busy() || !moveDns.verified(moveDomain())}
                onClose={() => {
                  if (!busy()) setMoveTarget(null);
                }}
                onPrimary={() => void changeAppAddress()}
                size="md"
                class="kd-app-move-modal"
              >
                <p class="kd-modal-lead">{interpolateApps(appsCopy().moveCurrent, { domain: target().domain })}</p>
                <DomainChoice
                  idPrefix="app-move"
                  copy={appsCopy()}
                  domain={moveDomain()}
                  onDomainChange={setMoveDomain}
                  dns={moveDns}
                  ip={instance().sshHost || ""}
                  ownLastStep={appsCopy().ownStep3App}
                  disabled={busy()}
                />
                <InlineNotification
                  kind={moveUpdate(target().slug) === "manual" ? "warning" : "info"}
                  lowContrast
                  hideCloseButton
                  title={appsCopy().moveWhatHappens}
                  subtitle={`${interpolateApps(
                    moveUpdate(target().slug) === "auto" ? appsCopy().addressAuto : moveUpdate(target().slug) === "none" ? appsCopy().addressNone : appsCopy().addressManual,
                    { app: target().name },
                  )} ${interpolateApps(appsCopy().moveOldRemoved, { domain: target().domain })}`}
                />
              </Modal>
            )}
          </Show>

          <Show when={credentials()}>
            {(details) => (
              <Modal data-kh-notrack passive heading={interpolateApps(appsCopy().signInTitle, { app: details().app })} onClose={() => setCredentials(null)} size="md">
                <p class="kd-modal-lead">{appsCopy().signInHelp}</p>
                <pre class="kh-app-credentials">{details().text}</pre>
              </Modal>
            )}
          </Show>

          <Show when={confirm()}>
            {(current) => (
              <Modal data-kh-track="instance_details.description"
                heading={current().title}
                danger={!["action", "rescue"].includes(current().kind) || current().value === "stop"}
                primaryText={confirmPrimaryText()}
                secondaryText={detailCopy().cancelButton}
                primaryDisabled={busy()}
                onClose={() => {
                  if (!busy()) setConfirm(null);
                }}
                onPrimary={confirmSubmit}
                size="sm"
              >
                <p>{current().description}</p>
              </Modal>
            )}
          </Show>

          <purchase.Popups />

          <Show when={storageStep() === 1 && storageQuote()}>
            {(quote) => (
              <Modal data-kh-track="instance_details.storage_details"
                heading={misc().extraStorage}
                primaryText={say("Continue")}
                secondaryText={detailCopy().cancelButton}
                onClose={() => setStorageStep(0)}
                onPrimary={() => setStorageStep(2)}
              >
                <p>{say("Add 30 GB to this server for $1 a month. Today you pay only for the time left until the next renewal.")}</p>
                <dl class="kd-dl kd-dl--compact kd-modal-fields">
                  {row(say("Current storage"), `${quote().currentStorageGb} GB`)}
                  {row(say("New storage"), `${quote().totalStorageGb} GB`)}
                  {row(detailCopy().proratedCharge, <strong>${Number(quote().amount).toFixed(2)}</strong>)}
                  {row(say("Next renewal"), new Date(quote().renewsAt).toLocaleDateString(locale(), { dateStyle: "long", timeZone: "UTC" }))}
                  {row(detailCopy().nextRenewalTotal, `$${(billingTotal(planPrice(), quote().billingMonths, instance().managed) + Number(quote().nextRenewalStorageAddonAmount)).toFixed(2)}`)}
                </dl>
                <InlineNotification kind="warning" lowContrast hideCloseButton class="kd-modal-note" title={say("Extra storage renews with the server and cannot be removed later.")} />
                <Show when={priceChanged()}>
                  <InlineNotification kind="warning" lowContrast hideCloseButton role="alert" class="kd-modal-note" title={say("The price has changed. Check the new amount before paying.")} />
                </Show>
              </Modal>
            )}
          </Show>

          <Show when={storageStep() === 2 && storageQuote()}>
            {(quote) => (
              <Modal data-kh-track="instance_details.storage_payment"
                heading={say("Confirm the payment")}
                primaryText={pending() === "storage-addon" ? detailCopy().working : say("Pay {{amount}} from balance", { amount: `$${Number(quote().amount).toFixed(2)}` })}
                secondaryText={detailCopy().cancelButton}
                primaryDisabled={busy()}
                onClose={() => {
                  if (!busy()) setStorageStep(0);
                }}
                onPrimary={() => void purchaseStorageAddon()}
              >
                <p>{say("{{amount}} will be taken from your balance, and 30 GB will be added to {{server}}.", { amount: `$${Number(quote().amount).toFixed(2)}`, server: instance().hostname })}</p>
              </Modal>
            )}
          </Show>

          <Show when={upgradeOpen()}>
            <Modal data-kh-track="instance_details.review_upgrade_2"
              heading={detailCopy().reviewUpgrade}
              primaryText={pending() === "upgrade" ? detailCopy().starting : say("Pay {{amount}} from balance", { amount: `$${Number(upgradeQuote()?.amount || 0).toFixed(2)}` })}
              secondaryText={detailCopy().cancelButton}
              primaryDisabled={busy() || !upgradeQuote()}
              onClose={() => {
                if (!busy()) setUpgradeOpen(false);
              }}
              onPrimary={() => void submitUpgrade()}
            >
              <p>{upgradeQuote()?.newCycle ? say("You pay {{amount}} now for one month. The server then renews automatically each month from your balance. You can turn this off at any time.", { amount: `$${Number(upgradeQuote().amount).toFixed(2)}` }) : detailCopy().upgradeReviewHelp}</p>
              <Show when={upgradeQuote()}>
                {(quote) => (
                  <dl class="kd-dl kd-dl--compact kd-modal-fields">
                    {row(detailCopy().currentPlan, `${quote().fromPlan.name} (${say("{{price}}/month", { price: `$${Number(quote().fromPlan.price).toFixed(2)}` })})`)}
                    {row(detailCopy().newPlan, `${quote().toPlan.name} (${say("{{price}}/month", { price: `$${Number(quote().toPlan.price).toFixed(2)}` })})`)}
                    {row(quote().newCycle ? detailCopy().freeUpgradeCharge : detailCopy().proratedCharge, <strong>${Number(quote().amount).toFixed(2)}</strong>)}
                    {row(say("Renewal period"), monthsLabel(currentProvisionCopy(), quote().billingMonths))}
                    {row(
                      detailCopy().nextRenewalTotal,
                      `$${(billingTotal(Number(quote().toPlan.price), quote().billingMonths) + (storageAddonBlocks() + (backupsPerMonth() ? backupMonthlyPrice(Number(quote().toPlan.price)) : 0)) * quote().billingMonths).toFixed(2)}`,
                    )}
                    {row(say("Next renewal"), new Date(quote().renewsAt).toLocaleString(locale()))}
                  </dl>
                )}
              </Show>
              <Show when={priceChanged()}>
                <InlineNotification kind="warning" lowContrast hideCloseButton role="alert" class="kd-modal-note" title={say("The price has changed. Check the new amount before paying.")} />
              </Show>
            </Modal>
          </Show>

          <Show when={reinstallOpen()}>
            <Modal data-kh-track="instance_details.reinstall"
              danger
              heading={`${detailCopy().reinstall}?`}
              primaryText={pending() === "reinstall" ? detailCopy().starting : detailCopy().eraseAndReinstall}
              secondaryText={detailCopy().cancelButton}
              primaryDisabled={busy() || !reinstallDistro()}
              onClose={() => {
                if (!busy()) setReinstallOpen(false);
              }}
              onPrimary={() => void reinstallOperatingSystem()}
            >
              <p>{detailCopy().eraseDataHelp}</p>
              <div class="kd-modal-fields">
                <Select data-kh-track="instance_details.new_distribution"
                  id="reinstall-distribution"
                  label={detailCopy().newDistribution}
                  value={reinstallDistro()}
                  onChange={setReinstallDistro}
                  disabled={busy()}
                  options={installable(distributions).map((distribution) => ({
                    value: distribution.name,
                    text: `${withCodename(distribution.name)} - ${distribution.release} - ${say(supportLabel(distribution.support))}`,
                  }))}
                />
                <OsHeavyNotice distro={reinstallDistro()} ramMb={Number(instance()?.ramMb || 0)} />
                <InlineNotification kind="warning" lowContrast hideCloseButton title={detailCopy().cannotUndo} />
              </div>
            </Modal>
          </Show>
        </>
      }
    >
      <Match when={loading()}>
        <header class="kd-page-header" aria-busy="true">
          <SkeletonText width="12%" />
          <SkeletonText heading width="30%" />
          <SkeletonText width="45%" />
        </header>
        <SkeletonText width="60%" />
        <KpiRowSkeleton />
        <PanelSkeleton lines={2} />
        <div class="kd-split">
          <PanelSkeleton lines={6} />
          <PanelSkeleton lines={3} />
        </div>
      </Match>
      <Match when={!instance() && loadStatus()}>
        {(code) => <LxcStatusScreen status={code()} fullPage={false} onRetry={() => void load()} />}
      </Match>
      <Match when={!instance()}>
        <PageHeader
          back={
            <CarbonLink data-kh-track="instance_details.instances" href="/dashboard/instances" size="sm">
              {copy().instances}
            </CarbonLink>
          }
          title={`${copy().instances}: ${copy().noFilter}`}
          lead={error()}
        />
      </Match>
    </Switch>
  );
}

// Free VPS: free indefinitely; stopped after 7 days without use, started again with one click.
function FreeVpsPanel(props: { inactiveSince: string | null; lastUsedAt: string | null; deleteAt: string | null; busy: boolean; reactivating: boolean; onReactivate: () => void }) {
  const misc = () => currentMiscCopy();
  const inactive = () => Boolean(props.inactiveSince);
  const dates = () =>
    (inactive()
      ? [
          [misc().freeVpsInactiveSince, props.inactiveSince],
          [misc().freeVpsDeletedOn, props.deleteAt],
        ]
      : [[misc().freeVpsLastUsed, props.lastUsedAt]]
    ).filter((row): row is [string, string] => Boolean(row[1]));
  return (
    <Panel
      title="Free VPS"
      description={misc().freeVpsPanelHelp}
      aside={<StatusTag status={inactive() ? "stopped" : "running"} label={inactive() ? misc().freeVpsStopped : misc().freeVpsActive} />}
    >
      <dl class="kd-dl">
        <div>
          <dt>{misc().freeVpsPrice}</dt>
          <dd>$0.00</dd>
        </div>
        <For each={dates()}>
          {([label, value]) => (
            <div>
              <dt>{label}</dt>
              <dd>{new Date(value).toLocaleString()}</dd>
            </div>
          )}
        </For>
      </dl>
      <Show when={inactive()} fallback={<p class="kd-muted">{misc().freeVpsKeepActive}</p>}>
        <div class="kd-action-row">
          <div>
            <p>{misc().freeVpsInactiveHelp}</p>
          </div>
          <div class="kd-action-row__controls">
            <Button data-kh-track="free_vps_panel.free_vps_reactivating" icon={Renew16} disabled={props.busy} onClick={() => props.onReactivate()}>
              {props.reactivating ? misc().freeVpsReactivating : misc().freeVpsReactivate}
            </Button>
          </div>
        </div>
      </Show>
    </Panel>
  );
}
