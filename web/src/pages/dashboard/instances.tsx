import { say } from "@/portal-text";
import { Show, createSignal, onCleanup } from "solid-js";
import { Button, CarbonLink, ContentSwitcher, InlineNotification } from "@/components/ui/carbon";
import { FeedbackToasts, PageHeader, Panel, SimpleTable, StatusTag, TableSkeleton, money } from "@/components/dashboard/ui";
import { currentDashboardUiCopy } from "@/lxc-dashboard-ui-i18n";
import { currentMiscCopy } from "@/lxc-misc-i18n";
import { currentDashboardCopy } from "@/lxc-dashboard-i18n";
import { currentDeployInstanceLabel } from "@/lxc-deploy-i18n";
import { may } from "@/lib/member-access";
import { OsLogo } from "@/components/OsLogo";
import { regionLabel } from "@/lib/region";
import AddLarge16 from "@carbon/icons/es/add--large/16";
import ChevronRight16 from "@carbon/icons/es/chevron--right/16";
import { portalFetch } from "@/lib/portal-fetch";
import { DEPLOYING_REFRESH_MS, isDeploying, serverList, type ListedServer } from "@/lib/server-list";
import { repeatWhileVisible } from "@/lib/visible-refresh";

const filters = [
  { value: "all", label: "All" },
  { value: "running", label: "Running" },
  { value: "frozen", label: "Frozen" },
  { value: "stopped", label: "Stopped" },
  { value: "deploying", label: "Deploying" },
  { value: "suspended", label: "Suspended" },
  { value: "failed", label: "Failed" },
] as const;

const FILTER_KEYS = {
  all: "filterAll",
  running: "filterRunning",
  frozen: "filterFrozen",
  stopped: "filterStopped",
  deploying: "filterDeploying",
  suspended: "filterSuspended",
  failed: "filterFailed",
} as const;

type InstanceFilter = (typeof filters)[number]["value"];

function normalizedStatus(status: unknown) {
  return String(status || "").toLowerCase();
}

export default function InstancesList() {
  const copy = () => currentDashboardCopy();
  const t = () => currentMiscCopy();
  const ui = () => currentDashboardUiCopy();
  const [filter, setFilter] = createSignal<InstanceFilter>("all");
  const [instances, setInstances] = createSignal<ListedServer[]>([]);
  const [loading, setLoading] = createSignal(true);
  const [error, setError] = createSignal<string | null>(null);
  const shown = () => (filter() === "all" ? instances() : instances().filter((i) => normalizedStatus(i.status) === filter()));

  const read = async () => {
    const response = await portalFetch("/api/instances");
    if (response.status === 401) {
      window.location.href = "/login";
      return;
    }
    if (!response.ok) throw new Error(say("Unable to load instances"));
    setInstances(serverList(await response.json()));
  };
  void read()
    .catch((err) => setError(err instanceof Error ? err.message : say("Unable to load instances")))
    .finally(() => setLoading(false));
  // A server that was just ordered shows its progress without a reload. Nothing is asked otherwise.
  onCleanup(repeatWhileVisible(async () => {
    if (isDeploying(instances())) await read();
  }, () => DEPLOYING_REFRESH_MS));

  const count = (value: InstanceFilter) =>
    value === "all" ? instances().length : instances().filter((instance) => normalizedStatus(instance.status) === value).length;

  return (
    <>
      <PageHeader
        title={copy().instances}
        actions={
          <Show when={may("billing.spend")}>
            <Button data-kh-track="instances_list.deploy" href="/deploy" icon={AddLarge16}>
              {currentDeployInstanceLabel()}
            </Button>
          </Show>
        }
      />

      <FeedbackToasts error={error()} onClearError={() => setError(null)} />

      <Show when={instances().some((i) => i.pending)}>
        <InlineNotification
          kind="info"
          lowContrast
          hideCloseButton
          title={say("Your server is being created. It takes a few minutes, and this page updates by itself.")}
        />
      </Show>

      <div class="kd-filter">
        <ContentSwitcher data-kh-track="instances_list.filter_status"
          label={ui().filterStatus}
          size="md"
          selected={filter()}
          onChange={(name) => setFilter(name as InstanceFilter)}
          items={filters.map((item) => ({ name: item.value, text: `${t()[FILTER_KEYS[item.value]]} (${count(item.value)})` }))}
        />
      </div>

      <Panel>
        <Show when={!loading()} fallback={<TableSkeleton columns={9} rows={4} />}>
          <SimpleTable
            label={copy().instances}
            columns={[
              // Manage first, so the action sits at the start of each row.
              { key: "manage", header: <span class="cds--visually-hidden">{copy().manage}</span> },
              { key: "os", header: "OS" },
              { key: "host", header: copy().hostname },
              { key: "plan", header: copy().plan },
              { key: "ip", header: "IPv4 / IPv6" },
              { key: "ssh", header: "SSH" },
              { key: "where", header: "Region / OS" },
              { key: "status", header: copy().status },
              { key: "price", header: copy().monthlySpend, align: "end" },
            ]}
            rows={shown().map((i) => ({
              id: i.id,
              cells: {
                os: <Show when={i.distribution}>{(name) => <OsLogo family={name()} size={24} label={name()} />}</Show>,
                host: (
                  <div class="kd-cell-stack">
                    <Show when={!i.pending} fallback={<span>{i.hostname}</span>}>
                      <CarbonLink data-kh-track="instances_list.open" href={`/dashboard/instances/${i.id}`}>{i.hostname}</CarbonLink>
                      <code class="kd-muted">{i.id}</code>
                    </Show>
                  </div>
                ),
                plan: i.planName,
                ip: (
                  <div class="kd-cell-stack">
                    <code>{i.sshHost || i.ipv4 || "Shared"}</code>
                    <code class="kd-muted">{i.ipv6 || "Shared"}</code>
                  </div>
                ),
                ssh: <code>{i.sshPort ? `ssh -p ${i.sshPort} root@${i.sshHost}` : "Pending"}</code>,
                where: (
                  <div class="kd-cell-stack">
                    <span>{regionLabel(i.region, i.hostCountry, i.hostContinent)}</span>
                    <span class="kd-muted">{i.distribution}</span>
                  </div>
                ),
                status: <StatusTag status={i.status} />,
                price: `${money(i.price)}/mo`,
                manage: (
                  <Show when={!i.pending}>
                    <Button data-kh-track="instances_list.manage" kind="ghost" size="sm" href={`/dashboard/instances/${i.id}`} icon={ChevronRight16}>
                      {copy().manage}
                    </Button>
                  </Show>
                ),
              },
            }))}
            empty={copy().noFilter}
          />
        </Show>
      </Panel>
    </>
  );
}
