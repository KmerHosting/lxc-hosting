import { PrivacyCard } from "@/components/privacy-choices";
import { say } from "@/portal-text";
import { dash } from "@/lib/app-urls";
import { For, Show, createMemo, createSignal, onCleanup } from "solid-js";
import { useNavigate } from "@solidjs/router";
import { ActionableNotification, Button, CarbonLink } from "@/components/ui/carbon";
import { Icon } from "@/components/ui/icon";
import {
  DocumentStatusTag,
  DownloadButton,
  FeedbackToasts,
  Kpi,
  KpiRowSkeleton,
  PageHeader,
  Panel,
  PanelSkeleton,
  SimpleTable,
  StatusTag,
  money,
  signedMoney,
} from "@/components/dashboard/ui";
import { currentDashboardCopy } from "@/lxc-dashboard-i18n";
import { currentDeployInstanceLabel } from "@/lxc-deploy-i18n";
import { currentDashboardUiCopy } from "@/lxc-dashboard-ui-i18n";
import { plans } from "@/data/plans";
import { may, member } from "@/lib/member-access";
import { freeGrants } from "@/lib/free-grants";
import { currentOfferCopy } from "@/lib/offer-copy";
import { FreeVpsRequestPanel, useFreeVpsRequest } from "@/components/FreeVpsRequest";
import { freeVpsRequestState } from "@/lib/free-vps-request";
import Activity20 from "@carbon/icons/es/activity/20";
import AddLarge16 from "@carbon/icons/es/add--large/16";
import Receipt20 from "@carbon/icons/es/receipt/20";
import VirtualMachine20 from "@carbon/icons/es/virtual-machine/20";
import Wallet16 from "@carbon/icons/es/wallet/16";
import Wallet20 from "@carbon/icons/es/wallet/20";
import { portalFetch } from "@/lib/portal-fetch";
import { DEPLOYING_REFRESH_MS, isDeploying, serverList } from "@/lib/server-list";
import { repeatWhileVisible } from "@/lib/visible-refresh";

const CENTRAL_CREDIT_URL = dash("/?view=credit");

function FreeOfferBanner() {
  const offer = () => currentOfferCopy();
  const navigate = useNavigate();
  const grants = freeGrants();
  const grant = () => grants()?.find((item) => plans.some((p) => p.code === item.planCode));
  return (
    <Show when={grant()}>
      {(current) => {
        const plan = () => plans.find((p) => p.code === current().planCode)!;
        return (
          <ActionableNotification data-kh-track="free_offer_banner.free_months"
            kind="success"
            lowContrast
            inline
            hideCloseButton
            title={offer().freeOfferAvailable.replace("{{plan}}", plan().name).replace("{{months}}", String(current().freeMonths))}
            actionLabel={offer().useFreeOffer}
            onAction={() => navigate(`/deploy?plan=${encodeURIComponent(plan().code)}&free=true`)}
          />
        );
      }}
    </Show>
  );
}

// Shown on the home page while a Free VPS request is open (pending, or its server is being created or suspended).
function OpenFreeVpsRequest() {
  const { request, reload } = useFreeVpsRequest();
  const open = () => {
    const current = request();
    return current && ["pending", "creating", "suspended"].includes(freeVpsRequestState(current)) ? current : null;
  };
  return <Show when={open()}>{(current) => <FreeVpsRequestPanel request={current()} onChanged={() => void reload()} compact />}</Show>;
}

type Billing = { balance: number; ledger: any[]; documents: any[] };

export default function Overview() {
  const copy = () => currentDashboardCopy();
  const ui = () => currentDashboardUiCopy();
  const [user, setUser] = createSignal<any | null>(null);
  const [instances, setInstances] = createSignal<any[]>([]);
  const [billing, setBilling] = createSignal<Billing>({ balance: 0, ledger: [], documents: [] });
  const [loading, setLoading] = createSignal(true);
  const [error, setError] = createSignal<string | null>(null);

  Promise.all([
    portalFetch("/api/auth/me").then((response) => response.json()),
    portalFetch("/api/instances").then(async (response) => {
      if (response.status === 401) window.location.href = "/login";
      if (!response.ok) throw new Error(say("Unable to load instances"));
      return response.json();
    }),
    portalFetch("/api/billing").then(async (response) => {
      if (response.status === 401) window.location.href = "/login";
      // A member whose role does not include billing: the page shows the servers alone.
      if (response.status === 403) return {};
      if (!response.ok) throw new Error(say("Unable to load billing"));
      return response.json();
    }),
  ])
    .then(([mePayload, instancesPayload, billingPayload]) => {
      setUser(mePayload.user || null);
      setInstances(serverList(instancesPayload));
      setBilling({ balance: Number(billingPayload.balance || 0), ledger: billingPayload.ledger || [], documents: billingPayload.documents || [] });
    })
    .catch((err) => setError(err instanceof Error ? err.message : say("Action failed")))
    .finally(() => setLoading(false));

  onCleanup(repeatWhileVisible(async () => {
    if (!isDeploying(instances())) return;
    const response = await portalFetch("/api/instances");
    if (response.ok) setInstances(serverList(await response.json()));
  }, () => DEPLOYING_REFRESH_MS));

  const stats = createMemo(() => {
    const running = instances().filter((i) => String(i.status).toLowerCase() === "running").length;
    const stopped = instances().filter((i) => String(i.status).toLowerCase() === "stopped").length;
    const monthlySpend = instances().reduce((sum, i) => sum + Number(i.price || 0), 0);
    const paidDocs = billing().documents.filter((doc) => doc.status === "paid").length;
    return { running, stopped, monthlySpend, paidDocs };
  });

  const displayName = () => user()?.fullName || user()?.email?.split("@")[0] || "there";

  return (
    <>
      <PageHeader
        title={copy().overview}
        lead={copy().welcome.replace("{name}", displayName())}
        actions={
          <>
            <Show when={may("billing.spend")}>
              <Button data-kh-track="overview.deploy" href="/deploy" icon={AddLarge16}>
                {currentDeployInstanceLabel()}
              </Button>
            </Show>
            <Show when={may("billing.view")}>
              <Button data-kh-track="overview.add_credit" kind="tertiary" href={CENTRAL_CREDIT_URL} icon={Wallet16}>
                {copy().addCredit}
              </Button>
            </Show>
          </>
        }
      />

      <FeedbackToasts error={error()} onClearError={() => setError(null)} />
      <Show when={!member()}>
        <FreeOfferBanner />
        <OpenFreeVpsRequest />
      </Show>
      <Show
        when={!loading()}
        fallback={
          <>
            <KpiRowSkeleton />
            <div class="kd-split">
              <PanelSkeleton table={{ columns: 5, rows: 3 }} />
              <PanelSkeleton lines={4} />
            </div>
            <PanelSkeleton table={{ columns: 6, rows: 2 }} />
          </>
        }
      >
        <div class="kd-kpis">
          <Show when={may("billing.view")}>
            <Kpi
              icon={<Icon icon={Wallet20} size={20} />}
              label={copy().creditBalance}
              value={money(billing().balance)}
              meta={
                <CarbonLink data-kh-track="overview.request_topup" href={CENTRAL_CREDIT_URL} size="sm">
                  {copy().requestTopup}
                </CarbonLink>
              }
            />
          </Show>
          <Kpi
            icon={<Icon icon={VirtualMachine20} size={20} />}
            label={copy().instances}
            value={instances().length}
            meta={
              <CarbonLink data-kh-track="overview.manage" href="/dashboard/instances" size="sm">
                {copy().manage}
              </CarbonLink>
            }
          />
          <Kpi icon={<Icon icon={Activity20} size={20} />} label={copy().runningNow} value={stats().running} meta={`${say("Stopped")}: ${stats().stopped}`} />
          <Show when={may("billing.view")}>
            <Kpi icon={<Icon icon={Receipt20} size={20} />} label={copy().monthlySpend} value={money(stats().monthlySpend)} meta={`${say("Paid")}: ${stats().paidDocs}`} />
          </Show>
        </div>

        <div class="kd-split">
          <Panel title={copy().liveInstances} aside={<CarbonLink data-kh-track="overview.view_all" href="/dashboard/instances">{copy().viewAll}</CarbonLink>}>
            <SimpleTable
              label={copy().liveInstances}
              columns={[
                { key: "host", header: copy().hostname },
                { key: "plan", header: copy().plan },
                { key: "status", header: copy().status },
                { key: "ssh", header: copy().ssh },
                { key: "renews", header: copy().renews },
              ]}
              rows={instances()
                .slice(0, 5)
                .map((i) => ({
                  id: i.id,
                  cells: {
                    host: i.pending ? i.hostname : <CarbonLink data-kh-track="overview.open_server" href={`/dashboard/instances/${i.id}`}>{i.hostname}</CarbonLink>,
                    plan: i.planName,
                    status: <StatusTag status={i.status} />,
                    ssh: <code>{i.sshPort ? `${i.sshHost}:${i.sshPort}` : "Pending"}</code>,
                    renews: i.renewsAt ? new Date(i.renewsAt).toLocaleDateString() : "Pending",
                  },
                }))}
              empty={copy().noServers}
            />
          </Panel>

          <Show when={may("billing.view")}>
            <Panel title={copy().creditActivity}>
              <Show when={billing().ledger.length} fallback={<p class="kd-muted">{copy().noCredit}</p>}>
                <ul class="kd-list">
                  <For each={billing().ledger.slice(0, 5)}>
                    {(item) => (
                      <li>
                        <div class="kd-list__row">
                          <span>{item.description}</span>
                          <strong class={Number(item.amount) >= 0 ? "kd-positive" : undefined}>{signedMoney(item.amount)}</strong>
                        </div>
                        <span class="kd-muted">{new Date(item.createdAt).toLocaleString()}</span>
                      </li>
                    )}
                  </For>
                </ul>
              </Show>
            </Panel>
          </Show>
        </div>

        <Show when={may("billing.view")}>
          <Panel title={copy().latestInvoices} aside={<CarbonLink data-kh-track="overview.open_billing" href="/dashboard/billing">{copy().openBilling}</CarbonLink>}>
            <SimpleTable
              label={copy().latestInvoices}
              columns={[
                { key: "number", header: ui().number },
                { key: "kind", header: "Type" },
                { key: "description", header: "Description" },
                { key: "amount", header: "Amount", align: "end" },
                { key: "status", header: copy().status },
                { key: "download", header: <span class="cds--visually-hidden">{copy().downloadPdf}</span>, align: "end" },
              ]}
              rows={billing()
                .documents.slice(0, 4)
                .map((doc) => ({
                  id: doc.id,
                  cells: {
                    number: <code>{doc.number}</code>,
                    kind: doc.kind,
                    description: doc.description,
                    amount: money(doc.amount),
                    status: <DocumentStatusTag status={doc.status} />,
                    download: <DownloadButton data-kh-track="overview.download_pdf" href={`/api/billing/documents/${doc.id}/download`} label={copy().downloadPdf} />,
                  },
                }))}
              empty={copy().latestInvoices}
            />
          </Panel>
        </Show>
      </Show>
      <PrivacyCard />
    </>
  );
}
