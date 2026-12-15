export type InstanceStatus =
  | "Running"
  | "Stopped"
  | "Frozen"
  | "Deploying"
  | "Suspended"
  | "Failed";

export type Instance = {
  id: string;
  hostname: string;
  planCode: string;
  planName: string;
  status: InstanceStatus;
  ipv4: string;
  ipv6: string;
  region: string;
  distribution: string;
  createdAt: string;
  renewsAt: string;
  price: number;
  cpu: number;
  ram: string;
  ssd: string;
  traffic: string;
  port: string;
  snapshotsUsed: number;
  snapshotsMax: number;
};

export const instances: Instance[] = [
  {
    id: "t2g-20260719012646104-r8p",
    hostname: "web-prod-01",
    planCode: "t2g",
    planName: "Tiny 2G",
    status: "Running",
    ipv4: "185.199.42.17",
    ipv6: "2a01:4f8:c17:2b1a::42",
    region: "DE-FRA",
    distribution: "Ubuntu 24.04 LTS",
    createdAt: "2026-05-14",
    renewsAt: "2026-08-14",
    price: 2.99,
    cpu: 1,
    ram: "2 GB",
    ssd: "30 GB",
    traffic: "3 TB",
    port: "200 Mbit/s",
    snapshotsUsed: 1,
    snapshotsMax: 2,
  },
  {
    id: "t1g-20260701094512001-a1b",
    hostname: "discord-bot",
    planCode: "t1g",
    planName: "Tiny 1G",
    status: "Running",
    ipv4: "185.199.42.83",
    ipv6: "2a01:4f8:c17:2b1a::83",
    region: "DE-FRA",
    distribution: "Debian 12",
    createdAt: "2026-04-02",
    renewsAt: "2026-08-02",
    price: 1.99,
    cpu: 1,
    ram: "1 GB",
    ssd: "20 GB",
    traffic: "2 TB",
    port: "200 Mbit/s",
    snapshotsUsed: 0,
    snapshotsMax: 1,
  },
  {
    id: "t512-20260710120000042-c9d",
    hostname: "cron-runner",
    planCode: "t512",
    planName: "Tiny 512",
    status: "Stopped",
    ipv4: "185.199.42.104",
    ipv6: "2a01:4f8:c17:2b1a::104",
    region: "US-NYC",
    distribution: "Alpine 3.24",
    createdAt: "2026-06-10",
    renewsAt: "2026-08-10",
    price: 1.00,
    cpu: 1,
    ram: "512 MB",
    ssd: "10 GB",
    traffic: "1 TB",
    port: "200 Mbit/s",
    snapshotsUsed: 1,
    snapshotsMax: 1,
  },
  {
    id: "t4g-20260718200145888-e2f",
    hostname: "staging-api",
    planCode: "t4g",
    planName: "Tiny 4G",
    status: "Deploying",
    ipv4: "—",
    ipv6: "—",
    region: "US-LAX",
    distribution: "Ubuntu 22.04 LTS",
    createdAt: "2026-07-18",
    renewsAt: "2026-08-18",
    price: 4.99,
    cpu: 2,
    ram: "4 GB",
    ssd: "50 GB",
    traffic: "5 TB",
    port: "200 Mbit/s",
    snapshotsUsed: 0,
    snapshotsMax: 3,
  },
];

export const invoices = [
  { number: "INV-2026-000482", date: "2026-07-14", amount: 2.99, status: "Paid", plan: "Tiny 2G" },
  { number: "INV-2026-000451", date: "2026-07-02", amount: 1.99, status: "Paid", plan: "Tiny 1G" },
  { number: "INV-2026-000420", date: "2026-06-14", amount: 2.99, status: "Paid", plan: "Tiny 2G" },
  { number: "INV-2026-000398", date: "2026-06-10", amount: 1.49, status: "Overdue", plan: "Tiny 512" },
];

export function statusClass(status: InstanceStatus | string): string {
  switch (status) {
    case "Running":
    case "running":
    case "Paid":
    case "paid":
    case "Operational":
    case "active":
    case "completed":
    case "installed":
      return "p-status-label--positive";
    case "Stopped":
    case "stopped":
    case "Frozen":
    case "frozen":
    case "Suspended":
    case "suspended":
      return "p-status-label--caution";
    case "Deploying":
    case "deploying":
    case "Draft":
      return "p-status-label--information";
    case "Failed":
    case "failed":
    case "Overdue":
      return "p-status-label--negative";
    default:
      return "p-status-label";
  }
}
