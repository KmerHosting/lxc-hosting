import { Show } from "solid-js";
import { databaseVersion, findEngine } from "@/data/databases";

// Shared by the database list and detail pages (the source exports them from its list route).
export type DatabaseSummary = {
  id: string;
  engine: string;
  engineVersion?: string | null;
  planCode: string;
  name: string;
  status: string;
  host: string;
  port: number | null;
  renewsAt: string | null;
  price: number | null;
  billingMonths: number | null;
};

export function statusLabel(status: string) {
  return (
    (
      {
        pending: "Setting up",
        installing: "Setting up",
        ready: "Running",
        stopped: "Stopped",
        failed: "Failed",
        suspended: "Suspended",
      } as Record<string, string>
    )[status] || status
  );
}

export function statusTone(status: string) {
  return status === "ready" ? "running" : status === "pending" || status === "installing" ? "deploying" : status;
}

export function EngineName(props: { engine: string; version?: string | null }) {
  const info = () => findEngine(props.engine);
  const shown = () => databaseVersion(info(), props.version);
  return (
    <span class="kd-db-engine">
      <Show when={info()}>{(engine) => <img src={engine().logo} alt="" width={20} height={20} />}</Show>
      <span>
        {info()?.name || props.engine}
        {shown() ? ` ${shown()}` : ""}
      </span>
    </span>
  );
}
