import { Show, createSignal, onCleanup } from "solid-js";
import { Button, CarbonLink } from "@/components/ui/carbon";
import { FeedbackToasts, PageHeader, Panel, SimpleTable, StatusTag, TableSkeleton, money } from "@/components/dashboard/ui";
import { EngineName, statusLabel, statusTone, type DatabaseSummary } from "@/components/dashboard/database-ui";
import { DATABASE_PLANS } from "@/data/databases";
import AddLarge16 from "@carbon/icons/es/add--large/16";
import { may } from "@/lib/member-access";
import { portalFetch } from "@/lib/portal-fetch";
import { say } from "@/portal-text";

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
        if (!response.ok) throw new Error(say("Unable to load your databases"));
        return response.json();
      })
      .then((payload) => active && setDatabases(payload.databases || []))
      .catch((err) => active && setError(err instanceof Error ? err.message : say("Unable to load your databases")))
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
        title={say("Databases")}
        lead={say("Managed PostgreSQL, MariaDB (MySQL compatible), MongoDB, Redis and SQLite. Each database runs in its own container, with TLS, an IP allowlist and daily backups.")}
        actions={
          <Show when={may("billing.spend")}>
            <Button data-kh-track="databases_list.create_database" href="/dashboard/databases/new" icon={AddLarge16}>
              {say("Create a database")}
            </Button>
          </Show>
        }
      />
      <FeedbackToasts error={error()} onClearError={() => setError(null)} />
      <Panel>
        <Show when={!loading()} fallback={<TableSkeleton columns={6} rows={3} />}>
          <Show
            when={databases().length > 0}
            fallback={
              <div class="kd-empty">
                <h3>{say("No databases yet")}</h3>
                <p class="kd-muted">{say("From {{price}}/month. Ready in a few minutes, reachable over TLS from your apps.", { price: money(DATABASE_PLANS[0].price) })}</p>
                <Show when={may("billing.spend")}>
                  <Button data-kh-track="databases_list.create_database_2" href="/dashboard/databases/new" icon={AddLarge16}>
                    {say("Create a database")}
                  </Button>
                </Show>
              </div>
            }
          >
            <SimpleTable
              label={say("Databases")}
              empty={say("No databases yet")}
              columns={[
                { key: "name", header: say("Name") },
                { key: "engine", header: say("Engine") },
                { key: "plan", header: say("Plan") },
                { key: "endpoint", header: say("Endpoint") },
                { key: "status", header: say("Status") },
                { key: "price", header: say("Price"), align: "end" },
              ]}
              rows={databases().map((db) => ({
                id: db.id,
                cells: {
                  name: <CarbonLink data-kh-track="databases_list.open" href={`/dashboard/databases/${db.id}`}>{db.name}</CarbonLink>,
                  engine: <EngineName engine={db.engine} version={db.engineVersion} />,
                  plan: DATABASE_PLANS.find((plan) => plan.code === db.planCode)?.name || db.planCode,
                  endpoint: db.port ? <code>{`${db.host}:${db.port}`}</code> : <span class="kd-muted">-</span>,
                  status: <StatusTag status={statusTone(db.status)} label={statusLabel(db.status)} />,
                  price: db.price ? say("{{price}}/month", { price: money(db.price) }) : "-",
                },
              }))}
            />
          </Show>
        </Show>
      </Panel>
    </>
  );
}
