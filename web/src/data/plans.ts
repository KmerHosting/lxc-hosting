export type Plan = {
  code: "t512" | "t1g" | "t2g" | "t4g" | "t8g" | "t12g" | "t16g";
  name: string;
  price: number;
  vcpu: number;
  ram: string;
  ssd: string;
  traffic: string;
  /** Extra public ports (TCP and UDP), besides the SSH port. */
  ports: number;
  snapshots: number;
  recommended?: boolean;
  workload: string;
};

export type BillingMonths = 1 | 3 | 6 | 12;

export const MANAGED_PRICE_MULTIPLIER = 1.2;

export const billingPeriods: Array<{ months: BillingMonths; label: string }> = [
  { months: 1, label: "1 month" },
  { months: 3, label: "3 months" },
  { months: 6, label: "6 months" },
  { months: 12, label: "12 months" },
];

export function managedMonthlyPrice(monthlyPrice: number, managed = false) {
  return Math.round((monthlyPrice * (managed ? MANAGED_PRICE_MULTIPLIER : 1) + Number.EPSILON) * 100) / 100;
}

export function billingTotal(monthlyPrice: number, months: BillingMonths, managed = false) {
  return Math.round((monthlyPrice * months * (managed ? MANAGED_PRICE_MULTIPLIER : 1) + Number.EPSILON) * 100) / 100;
}

export const plans: Plan[] = [
  {
    code: "t512",
    name: "Tiny 512",
    price: 1.00,
    vcpu: 1,
    ram: "512 MB",
    ssd: "10 GB",
    traffic: "1 TB",
    ports: 5,
    snapshots: 1,
    workload: "Small bots, cron jobs, learning",
  },
  {
    code: "t1g",
    name: "Tiny 1G",
    price: 1.99,
    vcpu: 1,
    ram: "1 GB",
    ssd: "20 GB",
    traffic: "2 TB",
    ports: 10,
    snapshots: 1,
    workload: "Personal websites, small APIs",
  },
  {
    code: "t2g",
    name: "Tiny 2G",
    price: 2.99,
    vcpu: 1,
    ram: "2 GB",
    ssd: "30 GB",
    traffic: "3 TB",
    ports: 20,
    snapshots: 2,
    workload: "Blogs, dev environments, Discord bots",
  },
  {
    code: "t4g",
    name: "Tiny 4G",
    price: 4.99,
    vcpu: 2,
    ram: "4 GB",
    ssd: "50 GB",
    traffic: "5 TB",
    ports: 20,
    snapshots: 3,
    workload: "Small production apps, staging",
  },
  {
    code: "t8g",
    name: "Tiny 8G",
    price: 8.99,
    vcpu: 4,
    ram: "8 GB",
    ssd: "100 GB",
    traffic: "8 TB",
    ports: 30,
    snapshots: 5,
    recommended: true,
    workload: "Busy sites, multi-service stacks",
  },
  {
    code: "t12g",
    name: "Tiny 12G",
    price: 12.99,
    vcpu: 6,
    ram: "12 GB",
    ssd: "120 GB",
    traffic: "12 TB",
    ports: 30,
    snapshots: 7,
    workload: "Larger production apps, databases",
  },
  {
    code: "t16g",
    name: "Tiny 16G",
    price: 14.99,
    vcpu: 8,
    ram: "16 GB",
    ssd: "150 GB",
    traffic: "16 TB",
    ports: 30,
    snapshots: 9,
    workload: "High-traffic apps, multi-service stacks",
  },
];

export type Distribution = {
  name: string;
  release: string;
  alias: string;
  variant: "default" | "cloud" | "minimal" | "openrc" | "systemd";
  source: "Ubuntu" | "Ubuntu Minimal" | "LXD Images";
  support: "Recommended" | "Stable" | "Advanced";
  description: string;
  useCases: string[];
};

export const distributions: Distribution[] = [
  {
    name: "Ubuntu 26.04 LTS",
    release: "resolute",
    alias: "ubuntu:26.04",
    variant: "default",
    source: "Ubuntu",
    support: "Stable",
    description: "Long-term support release with a wide choice of packages.",
    useCases: ["Websites", "APIs", "Node.js apps", "Databases"],
  },
  {
    name: "Ubuntu 24.04 LTS",
    release: "noble",
    alias: "ubuntu:24.04",
    variant: "default",
    source: "Ubuntu",
    support: "Recommended",
    description: "Long-term support release with a wide choice of packages.",
    useCases: ["Websites", "APIs", "Node.js apps", "Databases"],
  },
  {
    name: "Ubuntu 22.04 LTS",
    release: "jammy",
    alias: "ubuntu:22.04",
    variant: "default",
    source: "Ubuntu",
    support: "Stable",
    description: "Long-term support release with a wide choice of packages.",
    useCases: ["Websites", "APIs", "Node.js apps", "Databases"],
  },
  {
    name: "Debian 12",
    release: "bookworm",
    alias: "images:debian/12",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Stable base with low overhead and long-lived packages.",
    useCases: ["Websites", "Databases", "Automation"],
  },
  {
    name: "Debian 13",
    release: "trixie",
    alias: "images:debian/13",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Stable base with low overhead and long-lived packages.",
    useCases: ["Websites", "Databases", "Automation"],
  },
  {
    name: "Debian 14 (testing)",
    release: "forky",
    alias: "images:debian/14",
    variant: "default",
    source: "LXD Images",
    support: "Advanced",
    description: "Preview of the next release, for testing.",
    useCases: ["Testing"],
  },
  {
    name: "Debian Sid",
    release: "sid",
    alias: "images:debian/sid",
    variant: "default",
    source: "LXD Images",
    support: "Advanced",
    description: "Rolling release with very recent packages, for experienced users.",
    useCases: ["Development", "Testing", "Custom builds"],
  },
  {
    name: "Alpine 3.24",
    release: "3.24",
    alias: "images:alpine/3.24",
    variant: "default",
    source: "LXD Images",
    support: "Advanced",
    description: "Very small system for light services.",
    useCases: ["APIs", "Reverse proxy", "Small services"],
  },
  {
    name: "Alpine 3.23",
    release: "3.23",
    alias: "images:alpine/3.23",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Very small system for light services.",
    useCases: ["APIs", "Reverse proxy", "Small services"],
  },
  {
    name: "Alpine 3.22",
    release: "3.22",
    alias: "images:alpine/3.22",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Very small system for light services.",
    useCases: ["APIs", "Reverse proxy", "Small services"],
  },
  {
    name: "Alpine 3.21",
    release: "3.21",
    alias: "images:alpine/3.21",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Very small system for light services.",
    useCases: ["APIs", "Reverse proxy", "Small services"],
  },
  {
    name: "Alpine Edge",
    release: "edge",
    alias: "images:alpine/edge",
    variant: "default",
    source: "LXD Images",
    support: "Advanced",
    description: "Rolling release with very recent packages, for experienced users.",
    useCases: ["Development", "Testing", "Custom builds"],
  },
  {
    name: "Rocky Linux 9",
    release: "9",
    alias: "images:rockylinux/9",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Compatible with Red Hat Enterprise Linux (RHEL).",
    useCases: ["Business apps", "Hosting panels", "Migrations"],
  },
  {
    name: "Rocky Linux 8",
    release: "8",
    alias: "images:rockylinux/8",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Compatible with Red Hat Enterprise Linux (RHEL).",
    useCases: ["Business apps", "Hosting panels", "Migrations"],
  },
  {
    name: "AlmaLinux 9",
    release: "9",
    alias: "images:almalinux/9",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Compatible with Red Hat Enterprise Linux (RHEL).",
    useCases: ["Business apps", "Hosting panels", "Migrations"],
  },
  {
    name: "AlmaLinux 8",
    release: "8",
    alias: "images:almalinux/8",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Compatible with Red Hat Enterprise Linux (RHEL).",
    useCases: ["Business apps", "Hosting panels", "Migrations"],
  },
  {
    name: "CentOS Stream 10",
    release: "10-Stream",
    alias: "images:centos/10-Stream",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Compatible with Red Hat Enterprise Linux (RHEL).",
    useCases: ["Business apps", "Hosting panels", "Migrations"],
  },
  {
    name: "CentOS Stream 9",
    release: "9-Stream",
    alias: "images:centos/9-Stream",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Compatible with Red Hat Enterprise Linux (RHEL).",
    useCases: ["Business apps", "Hosting panels", "Migrations"],
  },
  {
    name: "Fedora 44",
    release: "44",
    alias: "images:fedora/44",
    variant: "default",
    source: "LXD Images",
    support: "Advanced",
    description: "Recent packages, with a new release about twice a year.",
    useCases: ["Development", "Testing"],
  },
  {
    name: "Fedora 43",
    release: "43",
    alias: "images:fedora/43",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Recent packages, with a new release about twice a year.",
    useCases: ["Development", "Testing"],
  },
  {
    name: "Amazon Linux 2023",
    release: "2023",
    alias: "images:amazonlinux/2023",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Compatible with the AWS package ecosystem.",
    useCases: ["Development", "Migrations"],
  },
  {
    name: "Arch Linux",
    release: "current",
    alias: "images:archlinux",
    variant: "default",
    source: "LXD Images",
    support: "Advanced",
    description: "Rolling release with very recent packages, for experienced users.",
    useCases: ["Development", "Testing", "Custom builds"],
  },
  {
    name: "Gentoo Linux (systemd)",
    release: "current",
    alias: "images:gentoo/systemd",
    variant: "systemd",
    source: "LXD Images",
    support: "Advanced",
    description: "Rolling release with very recent packages, for experienced users.",
    useCases: ["Development", "Testing", "Custom builds"],
  },
  {
    name: "Gentoo Linux (OpenRC)",
    release: "current",
    alias: "images:gentoo/openrc",
    variant: "openrc",
    source: "LXD Images",
    support: "Advanced",
    description: "Rolling release with very recent packages, for experienced users.",
    useCases: ["Development", "Testing", "Custom builds"],
  },
  {
    name: "Oracle Linux 9",
    release: "9",
    alias: "images:oracle/9",
    variant: "default",
    source: "LXD Images",
    support: "Advanced",
    description: "Compatible with Red Hat Enterprise Linux (RHEL).",
    useCases: ["Business apps", "Hosting panels", "Migrations"],
  },
  {
    name: "Oracle Linux 8",
    release: "8",
    alias: "images:oracle/8",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Compatible with Red Hat Enterprise Linux (RHEL).",
    useCases: ["Business apps", "Hosting panels", "Migrations"],
  },
  {
    name: "openEuler 24.03",
    release: "24.03",
    alias: "images:openeuler/24.03",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Enterprise system with RPM packages.",
    useCases: ["Websites", "Business apps", "Development"],
  },
  {
    name: "openSUSE 16.0",
    release: "16.0",
    alias: "images:opensuse/16.0",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Enterprise system with RPM packages.",
    useCases: ["Websites", "Business apps", "Development"],
  },
  {
    name: "openSUSE Tumbleweed",
    release: "tumbleweed",
    alias: "images:opensuse/tumbleweed",
    variant: "default",
    source: "LXD Images",
    support: "Advanced",
    description: "Rolling release with very recent packages, for experienced users.",
    useCases: ["Development", "Testing", "Custom builds"],
  },
  {
    name: "Devuan Excalibur",
    release: "excalibur",
    alias: "images:devuan/excalibur",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Compatible with Debian, without systemd.",
    useCases: ["Small services", "Older apps"],
  },
  {
    name: "Devuan Daedalus",
    release: "daedalus",
    alias: "images:devuan/daedalus",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Compatible with Debian, without systemd.",
    useCases: ["Small services", "Older apps"],
  },
  {
    name: "Linux Mint 21.3",
    release: "virginia",
    alias: "images:mint/21.3",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Based on Ubuntu, with the usual apt packages.",
    useCases: ["Development", "Learning"],
  },
  {
    name: "ALT Linux p11",
    release: "p11",
    alias: "images:alt/p11",
    variant: "default",
    source: "LXD Images",
    support: "Advanced",
    description: "Enterprise system with RPM packages.",
    useCases: ["Websites", "Business apps", "Development"],
  },
  {
    name: "ALT Linux Sisyphus",
    release: "Sisyphus",
    alias: "images:alt/Sisyphus",
    variant: "default",
    source: "LXD Images",
    support: "Advanced",
    description: "Rolling release with very recent packages, for experienced users.",
    useCases: ["Development", "Testing", "Custom builds"],
  },
  {
    name: "Slackware Current",
    release: "current",
    alias: "images:slackware",
    variant: "default",
    source: "LXD Images",
    support: "Advanced",
    description: "Traditional Linux where you manage services yourself.",
    useCases: ["Custom builds", "Learning"],
  },
  {
    name: "Void Linux",
    release: "current",
    alias: "images:voidlinux",
    variant: "default",
    source: "LXD Images",
    support: "Advanced",
    description: "Rolling release with very recent packages, for experienced users.",
    useCases: ["Development", "Testing", "Custom builds"],
  },
  {
    name: "OpenWrt 25.12",
    release: "25.12",
    alias: "images:openwrt/25.12",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "System for routing and network services.",
    useCases: ["Network services", "Testing"],
  },
  {
    name: "OpenWrt Snapshot",
    release: "snapshot",
    alias: "images:openwrt/snapshot",
    variant: "default",
    source: "LXD Images",
    support: "Advanced",
    description: "Preview of the next release, for testing.",
    useCases: ["Testing"],
  },
  {
    name: "Kali Linux",
    release: "current",
    alias: "images:kali",
    variant: "default",
    source: "LXD Images",
    support: "Advanced",
    description: "Security tools, for authorized tests only.",
    useCases: ["Security testing", "Learning"],
  },
];

/** Free VPS: one per account, on request, free indefinitely (inactive after 30 days without use). */
export const FREE_VPS_PLAN_CODE = "free";
export const FREE_VPS = {
  code: FREE_VPS_PLAN_CODE,
  name: "Free VPS",
  /** No new Free VPS can be created while true; existing ones stay. */
  outOfStock: false,
  vcpu: "1 vCPU",
  ram: "256 MB RAM",
  ssd: "3 GB disk",
  traffic: "3 GB traffic per month",
  port: "200 Mbit/s port",
  snapshots: "No snapshots",
} as const;

// What customers read next to a system: the "Recommended" one is shown as "Most popular".
export function supportLabel(support: string) {
  return support === "Recommended" ? "Most Popular" : support;
}

/** Real release codenames only (Ubuntu, Debian, Linux Mint). Names without one are left out. */
const CODENAMES: Record<string, string> = {
  "Ubuntu 26.04 LTS": "Resolute",
  "Ubuntu 24.04 LTS": "Noble",
  "Ubuntu 22.04 LTS": "Jammy",
  "Debian 12": "Bookworm",
  "Debian 13": "Trixie",
  "Debian 14 (testing)": "Forky",
  "Linux Mint 21.3": "Virginia",
};

export function codename(name: string): string {
  return CODENAMES[name] ?? "";
}

/** Distribution name with its codename, for lists: Ubuntu 24.04 LTS "Noble". */
export function withCodename(name: string): string {
  const code = codename(name);
  return code ? `${name} \u201c${code}\u201d` : name;
}

/** RAM (MB) a system needs to run comfortably. Below this we warn, never block. */
export function osMinRamMb(name: string): number {
  if (/^(Alpine|OpenWrt|Void)/.test(name)) return 128;
  if (/^(Debian|Devuan|Ubuntu|Slackware)/.test(name)) return 256;
  if (/^(Gentoo|openSUSE|Kali|Linux Mint)/.test(name)) return 1024;
  return 512;
}

export function isHeavyForRam(name: string, ramMb: number): boolean {
  return ramMb > 0 && ramMb < osMinRamMb(name);
}

export const FREE_VPS_RAM_MB = 256;
