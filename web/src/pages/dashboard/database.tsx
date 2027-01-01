import { Match, Show, Switch, createEffect, createMemo, createSignal, onCleanup } from "solid-js";
import { A, useParams } from "@solidjs/router";
import { Button, CodeSnippet, InlineLoading, InlineNotification, Modal, RadioButtonGroup, TextArea } from "@/components/ui/carbon";
import { FeedbackToasts, PageBreadcrumb, PageHeader, Panel, PanelSkeleton, SimpleTable, StatusTag, money } from "@/components/dashboard/ui";
import { EngineName, statusLabel, statusTone } from "@/components/dashboard/database-ui";
import { DAILY_BACKUPS_KEPT, DATABASE_PLANS, databaseVersion, findEngine } from "@/data/databases";
import { LxcStatusScreen } from "@/components/site/PlatformGate";
import Download16 from "@carbon/icons/es/download/16";
import Password16 from "@carbon/icons/es/password/16";
import Play16 from "@carbon/icons/es/play/16";
import Renew16 from "@carbon/icons/es/renew/16";
import Restart16 from "@carbon/icons/es/restart/16";
import Save16 from "@carbon/icons/es/save/16";
import Stop16 from "@carbon/icons/es/stop/16";
import View16 from "@carbon/icons/es/view/16";
import ViewOff16 from "@carbon/icons/es/view--off/16";
import { may, memberRefusal } from "@/lib/member-access";
import { portalFetch } from "@/lib/portal-fetch";
import { say } from "@/portal-text";

type Database = {
  id: string;
  instanceId: string | null;
  engine: string;
  engineVersion?: string | null;
  planCode: string;
  name: string;
  status: string;
  runtimeStatus: string | null;
  errorMessage: string | null;
  host: string;
  port: number | null;
  database: string;
  user: string | null;
  password: string | null;
  connectionString: string | null;
  tls: string | null;
  allowAny: boolean;
  allowlist: string[];
  billingStatus: string | null;
  autoRenew: boolean | null;
  renewsAt: string | null;
  cancelAt: string | null;
  billingMonths: number | null;
  price: number | null;
  ramMb: number | null;
  diskGb: number | null;
  createdAt: string;
  lastBackupAt: string | null;
};

type Backup = { id: string; kind: "daily" | "manual"; sizeBytes: number; createdAt: string };

function size(bytes: number) {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
  return `${(bytes / 1024 / 1024 / 1024).toFixed(2)} GB`;
}

const dateTime = (value: string | null) => (value ? new Date(value).toLocaleString() : "-");
const date = (value: string | null) => (value ? new Date(value).toLocaleDateString() : "-");

// Example commands per engine, shown under the connection details.
function clientCommand(db: Database) {
  const target = `${db.host}`;
  switch (db.engine) {
    case "postgresql":
      return `psql "host=${target} port=${db.port} dbname=${db.database} user=${db.user} sslmode=require"`;
    case "mariadb":
      return `mariadb -h ${target} -P ${db.port} -u ${db.user} -p --ssl ${db.database}`;
    case "mongodb":
      return `mongosh "mongodb://${target}:${db.port}/${db.database}?tls=true&authSource=admin" -u ${db.user} -p`;
    case "redis":
      return `redis-cli --tls -h ${target} -p ${db.port} --user ${db.user} --askpass`;
    case "sqlite":
      return `turso db shell "libsql://${target}:${db.port}?authToken=<token>"`;
    default:
      return "";
  }
}

type Confirm = null | { kind: "reset" | "restore" | "stop"; backup?: Backup };

export default function DatabaseDetail() {
  const params = useParams();
  const [db, setDb] = createSignal<Database | null>(null);
  const [backups, setBackups] = createSignal<Backup[]>([]);
  const [loading, setLoading] = createSignal(true);
  const [loadStatus, setLoadStatus] = createSignal<number | null>(null);
  const [error, setError] = createSignal<string | null>(null);
  const [success, setSuccess] = createSignal<string | null>(null);
  const [busy, setBusy] = createSignal<string | null>(null);
  const [showSecret, setShowSecret] = createSignal(false);
  const [allowAny, setAllowAny] = createSignal(true);
  const [allowText, setAllowText] = createSignal("");
  const [confirm, setConfirm] = createSignal<Confirm>(null);

  const load = async () => {
    const response = await portalFetch(`/api/databases/${params.id}`).catch(() => null);
    if (response?.status === 401) {
      window.location.href = "/login";
      return;
    }
    if (!response?.ok) {
      setLoadStatus(response?.status ?? 503);
      setError(response?.status === 404 ? say("Database not found") : say("Unable to load the database"));
      setLoading(false);
      return;
    }
    const payload = await response.json();
    setLoadStatus(null);
    setDb(payload.database);
    setBackups(payload.backups || []);
    setLoading(false);
    return payload.database as Database;
  };

  createEffect(() => {
    params.id;
    void load().then((loaded) => {
      if (!loaded) return;
      setAllowAny(loaded.allowAny);
      setAllowText(loaded.allowlist.join("\n"));
    });
  });

  // While the database is being set up, check again every 10 seconds.
  const settingUp = () => db()?.status === "pending" || db()?.status === "installing";
  createEffect(() => {
    if (!settingUp()) return;
    const timer = window.setInterval(() => void load(), 10_000);
    onCleanup(() => window.clearInterval(timer));
  });

  async function act(action: string, body: Record<string, unknown> = {}, done?: string) {
    setBusy(action);
    setError(null);
    setSuccess(null);
    const response = await portalFetch(`/api/databases/${params.id}`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ action, ...body }),
    }).catch(() => null);
    const payload = response ? await response.json().catch(() => ({})) : {};
    setBusy(null);
    if (!response?.ok) {
      setError(payload.error || say("The action failed"));
      return false;
    }
    if (done) setSuccess(done);
    await load();
    return true;
  }

  const allowlist = createMemo(() =>
    allowText()
      .split(/[\s,]+/)
      .map((entry) => entry.trim())
      .filter(Boolean),
  );

  return (
    <Switch>
      <Match when={loading()}>
        <PanelSkeleton />
      </Match>
      <Match when={!db() && loadStatus()}>
        <LxcStatusScreen
          status={loadStatus()!}
          fullPage={false}
          onRetry={() => {
            setLoading(true);
            void load();
          }}
        />
      </Match>
      <Match when={!db()}>
        <PageHeader title={say("Database")} />
        <FeedbackToasts error={error()} onClearError={() => setError(null)} />
      </Match>
      <Match when={db()}>
        {(current) => {
          const engine = () => findEngine(current().engine);
          const plan = () => DATABASE_PLANS.find((item) => item.code === current().planCode);
          const ready = () => current().status === "ready" || current().status === "stopped";
          const running = () => current().runtimeStatus === "running";
          const accessChanged = () => allowAny() !== current().allowAny || allowlist().join(",") !== current().allowlist.join(",");
          const confirmRun = () => {
            const pending = confirm();
            setConfirm(null);
            if (pending?.kind === "reset") void act("reset-password", {}, current().engine === "sqlite" ? say("New token created") : say("Password reset"));
            else if (pending?.kind === "stop") void act("stop", {}, say("Database stopped"));
            else if (pending?.backup) void act("restore", { backupId: pending.backup.id }, say("Backup restored"));
          };
          return (
            <>
              <PageBreadcrumb trail={[{ label: say("Databases"), to: "/dashboard/databases" }, { label: current().name }]} />
              <PageHeader
                title={current().name}
                lead={`${engine()?.name || current().engine} ${databaseVersion(engine(), current().engineVersion)} · ${say("{{plan}} plan", { plan: plan()?.name || current().planCode })}`}
                actions={
                  ready() ? (
                    <div class="kd-actions">
                      <Show
                        when={running()}
                        fallback={
                          <Button data-kh-track="database_detail.start" size="md" icon={Play16} disabled={Boolean(busy())} onClick={() => void act("start", {}, say("Database started"))}>
                            {say("Start")}
                          </Button>
                        }
                      >
                        <Button data-kh-track="database_detail.restart" kind="tertiary" size="md" icon={Restart16} disabled={Boolean(busy())} onClick={() => void act("restart", {}, say("Database restarted"))}>
                          {say("Restart")}
                        </Button>
                        <Button data-kh-track="database_detail.stop" kind="danger--tertiary" size="md" icon={Stop16} disabled={Boolean(busy())} onClick={() => setConfirm({ kind: "stop" })}>
                          {say("Stop")}
                        </Button>
                      </Show>
                    </div>
                  ) : null
                }
              />
              <FeedbackToasts error={error()} message={success()} onClearError={() => setError(null)} onClearMessage={() => setSuccess(null)} />

              <Show when={settingUp()}>
                <Panel>
                  <InlineLoading description={say("Setting up {{name}}. This takes a few minutes; this page updates by itself.", { name: engine()?.name || current().name })} />
                </Panel>
              </Show>
              <Show when={current().status === "failed"}>
                <InlineNotification kind="error" lowContrast hideCloseButton title={say("The database could not be set up.")} subtitle={current().errorMessage || say("Contact support.")} />
              </Show>
              <Show when={current().status === "suspended"}>
                <InlineNotification kind="warning" lowContrast hideCloseButton title={say("This database is suspended.")} subtitle={say("Add credit and renew it from Billing to reconnect it.")} />
              </Show>

              <div class="kd-grid-2">
                <Panel
                  title={say("Connection")}
                  description={
                    current().tls === "letsencrypt" ? say("TLS with a Let's Encrypt certificate. Clients can verify it normally.") : current().tls ? say("TLS on every connection.") : undefined
                  }
                >
                  <dl class="kd-dl">
                    <div>
                      <dt>{say("Engine")}</dt>
                      <dd>
                        <EngineName engine={current().engine} version={current().engineVersion} />
                      </dd>
                    </div>
                    <div>
                      <dt>{say("Status")}</dt>
                      <dd>
                        <StatusTag status={statusTone(current().status)} label={statusLabel(current().status)} />
                      </dd>
                    </div>
                    <div>
                      <dt>{say("Host")}</dt>
                      <dd>
                        <code>{current().host}</code>
                      </dd>
                    </div>
                    <div>
                      <dt>{say("Port")}</dt>
                      <dd>
                        <code>{current().port ?? "-"}</code>
                      </dd>
                    </div>
                    <Show when={current().engine !== "sqlite" && current().engine !== "redis"}>
                      <div>
                        <dt>{say("Database")}</dt>
                        <dd>
                          <code>{current().database}</code>
                        </dd>
                      </div>
                    </Show>
                    <Show when={current().user}>
                      <div>
                        <dt>{say("User")}</dt>
                        <dd>
                          <code>{current().user}</code>
                        </dd>
                      </div>
                    </Show>
                    <div>
                      <dt>{current().engine === "sqlite" ? say("Token") : say("Password")}</dt>
                      <dd>
                        <Show
                          when={current().password}
                          fallback={
                            <span class="kd-muted">
                              {may("services.access") ? say("Available once the database is ready") : memberRefusal("member_permission_required")}
                            </span>
                          }
                        >
                          <span class="kd-secret">
                            <code>{showSecret() ? current().password : "•".repeat(16)}</code>
                            <Button data-kh-notrack
                              kind="ghost"
                              size="sm"
                              iconOnly
                              icon={showSecret() ? ViewOff16 : View16}
                              label={showSecret() ? say("Hide") : say("Show")}
                              onClick={() => setShowSecret(!showSecret())}
                            />
                          </span>
                        </Show>
                      </dd>
                    </div>
                  </dl>
                  <Show when={current().connectionString}>
                    <h4 class="kd-subtitle">{say("Connection string")}</h4>
                    <CodeSnippet data-kh-notrack type="single" feedback={say("Copied")} class="kd-snippet" code={current().connectionString!} />
                    <h4 class="kd-subtitle">{say("From a terminal")}</h4>
                    <CodeSnippet data-kh-notrack type="single" feedback={say("Copied")} class="kd-snippet" code={clientCommand(current())} />
                  </Show>
                  <Show when={ready()}>
                    <Button data-kh-track="database_detail.new_token" kind="tertiary" size="sm" icon={Password16} disabled={Boolean(busy())} onClick={() => setConfirm({ kind: "reset" })}>
                      {current().engine === "sqlite" ? say("New token") : say("Reset password")}
                    </Button>
                  </Show>
                </Panel>

                <Panel title={say("Who can connect")} description={say("Connections from other addresses are refused before they reach the database.")}>
                  <RadioButtonGroup data-kh-notrack
                    legend={<span class="cds--visually-hidden">{say("Who can connect")}</span>}
                    name="db-access"
                    orientation="vertical"
                    value={allowAny() ? "any" : "list"}
                    onChange={(value) => setAllowAny(value === "any")}
                    options={[
                      { id: "db-access-any", value: "any", label: say("From anywhere (TLS and password)") },
                      { id: "db-access-list", value: "list", label: say("Only from these IP addresses") },
                    ]}
                  />
                  <Show when={!allowAny()}>
                    <TextArea
                      id="db-allowlist"
                      label={say("IP addresses or ranges")}
                      rows={5}
                      value={allowText()}
                      onValue={setAllowText}
                      placeholder={"203.0.113.10\n198.51.100.0/24"}
                      helper={say("One per line. IPv4 or IPv6, with an optional /range.")}
                    />
                  </Show>
                  <Button data-kh-notrack
                    size="sm"
                    icon={Save16}
                    disabled={!accessChanged() || Boolean(busy())}
                    onClick={() => void act("access", { allowAny: allowAny(), allowlist: allowlist() }, say("Access list saved"))}
                  >
                    {busy() === "access" ? say("Saving...") : say("Save")}
                  </Button>
                </Panel>
              </div>

              <Panel
                title={say("Backups")}
                description={say("A backup is taken every day and the last {{count}} are kept. Restoring replaces the current data.", { count: DAILY_BACKUPS_KEPT })}
                aside={
                  ready() && running() ? (
                    <Button data-kh-track="database_detail.back_up_now" kind="tertiary" size="sm" icon={Renew16} disabled={Boolean(busy())} onClick={() => void act("backup", {}, say("Backup taken"))}>
                      {busy() === "backup" ? say("Backing up...") : say("Back up now")}
                    </Button>
                  ) : null
                }
              >
                <Show
                  when={backups().length > 0}
                  fallback={<p class="kd-muted">{ready() ? say("The first daily backup runs within the hour.") : say("Backups start once the database is ready.")}</p>}
                >
                  <SimpleTable
                    label={say("Backups")}
                    empty={say("No backups yet")}
                    columns={[
                      { key: "when", header: say("Taken") },
                      { key: "kind", header: say("Type") },
                      { key: "size", header: say("Size") },
                      { key: "actions", header: <span class="cds--visually-hidden">{say("Actions")}</span>, align: "end" },
                    ]}
                    rows={backups().map((backup) => ({
                      id: backup.id,
                      cells: {
                        when: dateTime(backup.createdAt),
                        kind: backup.kind === "daily" ? say("Daily") : say("Manual"),
                        size: size(backup.sizeBytes),
                        actions: (
                          <div class="kd-actions kd-actions--end">
                            <Button data-kh-track="database_detail.download" kind="ghost" size="sm" icon={Download16} href={`/api/databases/${current().id}/backups/${backup.id}`}>
                              {say("Download")}
                            </Button>
                            <Button data-kh-track="database_detail.restore" kind="ghost" size="sm" disabled={Boolean(busy()) || !running()} onClick={() => setConfirm({ kind: "restore", backup })}>
                              {say("Restore")}
                            </Button>
                          </div>
                        ),
                      },
                    }))}
                  />
                </Show>
              </Panel>

              <Panel title={say("Billing")}>
                <dl class="kd-dl">
                  <div>
                    <dt>{say("Price")}</dt>
                    <dd>{current().price ? say("{{price}}/month", { price: money(current().price) }) : "-"}</dd>
                  </div>
                  <div>
                    <dt>{say("Resources")}</dt>
                    <dd>{plan() ? `${plan()!.ramMb >= 1024 ? `${plan()!.ramMb / 1024} GB` : `${plan()!.ramMb} MB`} RAM · ${say("{{size}} GB storage", { size: plan()!.diskGb })}` : "-"}</dd>
                  </div>
                  <div>
                    <dt>{current().cancelAt ? say("Ends") : say("Renews")}</dt>
                    <dd>{current().cancelAt ? date(current().cancelAt) : `${date(current().renewsAt)}${current().autoRenew === false ? ` (${say("automatic renewal off")})` : ""}`}</dd>
                  </div>
                  <div>
                    <dt>{say("Created")}</dt>
                    <dd>{date(current().createdAt)}</dd>
                  </div>
                </dl>
                <Show when={current().instanceId}>
                  {(instanceId) => (
                    <p class="kd-muted">
                      {say("Renewal, billing period and cancellation are managed like your servers:")}{" "}
                      <A data-kh-track="database_detail.open_billing_settings" href={`/dashboard/instances/${encodeURIComponent(instanceId())}#billing`}>{say("open billing settings")}</A>.
                    </p>
                  )}
                </Show>
              </Panel>

              <Show when={confirm()}>
                {(pending) => (
                  <Modal data-kh-track="database_detail.create_new_token"
                    danger={pending().kind !== "reset"}
                    heading={
                      pending().kind === "reset"
                        ? current().engine === "sqlite"
                          ? say("Create a new token?")
                          : say("Reset the password?")
                        : pending().kind === "stop"
                          ? say("Stop the database?")
                          : say("Restore this backup?")
                    }
                    primaryText={pending().kind === "reset" ? say("Reset") : pending().kind === "stop" ? say("Stop") : say("Restore")}
                    secondaryText={say("Cancel")}
                    onClose={() => setConfirm(null)}
                    onPrimary={confirmRun}
                  >
                    <p>
                      {pending().kind === "reset"
                        ? say("Apps using the current credentials will be disconnected until you update them.")
                        : pending().kind === "stop"
                          ? say("Apps lose access until you start it again. You keep paying for it while it is stopped.")
                          : say("The data is replaced by the backup taken {{date}}. Changes made since then are lost.", { date: dateTime(pending().backup?.createdAt || null) })}
                    </p>
                  </Modal>
                )}
              </Show>
            </>
          );
        }}
      </Match>
    </Switch>
  );
}
