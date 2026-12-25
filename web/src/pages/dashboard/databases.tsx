import { Show, createSignal, onCleanup } from "solid-js";
import { Button, CarbonLink } from "@/components/ui/carbon";
import { FeedbackToasts, PageHeader, Panel, SimpleTable, StatusTag, TableSkeleton, money } from "@/components/dashboard/ui";
import { EngineName, statusLabel, statusTone, type DatabaseSummary } from "@/components/dashboard/database-ui";
import { DATABASE_PLANS } from "@/data/databases";
import AddLarge16 from "@carbon/icons/es/add--large/16";
import { portalFetch } from "@/lib/portal-fetch";

export default function DatabasesList() {
  const [databases, setDatabases] = createSignal<DatabaseSummary[]>([]);
  const [loading, setLoading] = createSignal(true);
  const [error, setError] = createSignal<string | null>(null);
  let active = true;

  const load = () =>
    portalFetch("/api/databases")
      .then(async (response) => {
        if (response.status === 401) {
          window.location.href = "/login";
          return { databases: [] };
        }
        if (!response.ok) throw new Error("Unable to load your databases");
        return response.json();
      })
      .then((payload) => active && setDatabases(payload.databases || []))
      .catch((err) => active && setError(err instanceof Error ? err.message : "Unable to load your databases"))
      .finally(() => active && setLoading(false));
  void load();
  // Refresh while a database is being set up.
  const timer = window.setInterval(() => {
    if (databases().some((db) => db.status === "pending" || db.status === "installing")) void load();
  }, 10_000);
  onCleanup(() => {
    active = false;
    window.clearInterval(timer);
  });

  return (
    <>
      <PageHeader
        title="Databases"
        lead="Managed PostgreSQL, MariaDB (MySQL compatible), MongoDB, Redis and SQLite. Each database runs in its own container, with TLS, an IP allowlist and daily backups."
        actions={
          <Button href="/dashboard/databases/new" icon={AddLarge16}>
            Create a database
          </Button>
        }
      />
      <FeedbackToasts error={error()} onClearError={() => setError(null)} />
      <Panel>
        <Show when={!loading()} fallback={<TableSkeleton columns={6} rows={3} />}>
          <Show
            when={databases().length > 0}
            fallback={
              <div class="kd-empty">
                <h3>No databases yet</h3>
                <p class="kd-muted">From {money(DATABASE_PLANS[0].price)}/month. Ready in a few minutes, reachable over TLS from your apps.</p>
                <Button href="/dashboard/databases/new" icon={AddLarge16}>
                  Create a database
                </Button>
              </div>
            }
          >
            <SimpleTable
              label="Databases"
              empty="No databases yet"
              columns={[
                { key: "name", header: "Name" },
                { key: "engine", header: "Engine" },
                { key: "plan", header: "Plan" },
                { key: "endpoint", header: "Endpoint" },
                { key: "status", header: "Status" },
                { key: "price", header: "Price", align: "end" },
              ]}
              rows={databases().map((db) => ({
                id: db.id,
                cells: {
                  name: <CarbonLink href={`/dashboard/databases/${db.id}`}>{db.name}</CarbonLink>,
                  engine: <EngineName engine={db.engine} version={db.engineVersion} />,
                  plan: DATABASE_PLANS.find((plan) => plan.code === db.planCode)?.name || db.planCode,
                  endpoint: db.port ? <code>{`${db.host}:${db.port}`}</code> : <span class="kd-muted">-</span>,
                  status: <StatusTag status={statusTone(db.status)} label={statusLabel(db.status)} />,
                  price: db.price ? `${money(db.price)}/month` : "-",
                },
              }))}
            />
          </Show>
        </Show>
      </Panel>
    </>
  );
}
