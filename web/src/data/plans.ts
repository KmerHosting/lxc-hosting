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
    description: "Newest Ubuntu LTS image for current packages and long-term support.",
    useCases: ["new websites", "modern APIs", "Node.js apps", "general hosting"],
  },
  {
    name: "Ubuntu 24.04 LTS",
    release: "noble",
    alias: "ubuntu:24.04",
    variant: "default",
    source: "Ubuntu",
    support: "Recommended",
    description: "Current Ubuntu LTS with broad package support and predictable operations.",
    useCases: ["websites", "APIs", "Node.js apps", "general hosting"],
  },
  {
    name: "Ubuntu 22.04 LTS",
    release: "jammy",
    alias: "ubuntu:22.04",
    variant: "default",
    source: "Ubuntu",
    support: "Stable",
    description: "Older Ubuntu LTS for software stacks that are not ready for 24.04 yet.",
    useCases: ["legacy apps", "control panels", "stable production workloads"],
  },
  {
    name: "Debian 12",
    release: "bookworm",
    alias: "images:debian/12",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Conservative Linux base with low overhead and long-lived packages.",
    useCases: ["Nginx sites", "databases", "backend services", "automation"],
  },
  {
    name: "Debian 13",
    release: "trixie",
    alias: "images:debian/13",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Latest Debian stable release with a conservative base and newer packages than Debian 12.",
    useCases: ["Nginx sites", "backend services", "automation", "modern Debian stacks"],
  },
  {
    name: "Debian 14 (testing)",
    release: "forky",
    alias: "images:debian/14",
    variant: "default",
    source: "LXD Images",
    support: "Advanced",
    description: "Debian testing image for validating software against the next Debian release.",
    useCases: ["compatibility testing", "newer packages", "pre-release validation"],
  },
  {
    name: "Debian Sid",
    release: "sid",
    alias: "images:debian/sid",
    variant: "default",
    source: "LXD Images",
    support: "Advanced",
    description: "Rolling Debian development branch for experienced users who need very recent packages.",
    useCases: ["package testing", "development", "rolling Debian environments"],
  },
  {
    name: "Alpine 3.24",
    release: "3.24",
    alias: "images:alpine/3.24",
    variant: "default",
    source: "LXD Images",
    support: "Advanced",
    description: "Very small image for users who want a minimal musl-based environment.",
    useCases: ["tiny services", "reverse proxies", "resource-constrained containers"],
  },
  {
    name: "Alpine 3.23",
    release: "3.23",
    alias: "images:alpine/3.23",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Compact Alpine release for lightweight services that require a pinned package base.",
    useCases: ["small APIs", "reverse proxies", "container tooling"],
  },
  {
    name: "Alpine 3.22",
    release: "3.22",
    alias: "images:alpine/3.22",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Maintained Alpine branch for small, security-focused Linux environments.",
    useCases: ["minimal web services", "automation", "network utilities"],
  },
  {
    name: "Alpine 3.21",
    release: "3.21",
    alias: "images:alpine/3.21",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Compatibility release for applications pinned to the Alpine 3.21 package set.",
    useCases: ["legacy Alpine apps", "migration staging", "small services"],
  },
  {
    name: "Alpine Edge",
    release: "edge",
    alias: "images:alpine/edge",
    variant: "default",
    source: "LXD Images",
    support: "Advanced",
    description: "Rolling Alpine branch with the newest packages and a faster update cadence.",
    useCases: ["package testing", "latest runtimes", "development"],
  },
  {
    name: "Rocky Linux 9",
    release: "9",
    alias: "images:rockylinux/9",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "RHEL-compatible base for enterprise-style Linux workloads.",
    useCases: ["enterprise apps", "cPanel-like stacks", "RHEL-compatible tooling"],
  },
  {
    name: "Rocky Linux 8",
    release: "8",
    alias: "images:rockylinux/8",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Older supported Rocky Linux branch for RHEL 8 compatible software.",
    useCases: ["RHEL 8 applications", "hosting panels", "migration workloads"],
  },
  {
    name: "AlmaLinux 9",
    release: "9",
    alias: "images:almalinux/9",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "RHEL-compatible distribution with predictable package behavior.",
    useCases: ["business apps", "RHEL migrations", "hosting panels"],
  },
  {
    name: "AlmaLinux 8",
    release: "8",
    alias: "images:almalinux/8",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Supported AlmaLinux 8 image for applications tied to the RHEL 8 ecosystem.",
    useCases: ["enterprise compatibility", "older hosting stacks", "RHEL 8 migrations"],
  },
  {
    name: "CentOS Stream 10",
    release: "10-Stream",
    alias: "images:centos/10-Stream",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Current CentOS Stream branch tracking the next generation of Enterprise Linux.",
    useCases: ["enterprise development", "RHEL compatibility", "CI environments"],
  },
  {
    name: "CentOS Stream 9",
    release: "9-Stream",
    alias: "images:centos/9-Stream",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "CentOS Stream 9 base for established Enterprise Linux development workflows.",
    useCases: ["enterprise apps", "RHEL testing", "build servers"],
  },
  {
    name: "Fedora 44",
    release: "44",
    alias: "images:fedora/44",
    variant: "default",
    source: "LXD Images",
    support: "Advanced",
    description: "Fast-moving Linux base with newer packages.",
    useCases: ["developer environments", "new language runtimes", "testing"],
  },
  {
    name: "Fedora 43",
    release: "43",
    alias: "images:fedora/43",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Previous Fedora release for workloads that have not moved to Fedora 44 yet.",
    useCases: ["development", "compatibility testing", "recent Linux tooling"],
  },
  {
    name: "Amazon Linux 2023",
    release: "2023",
    alias: "images:amazonlinux/2023",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Amazon Linux environment for applications designed around the AWS package ecosystem.",
    useCases: ["AWS-compatible development", "cloud migrations", "RPM applications"],
  },
  {
    name: "Arch Linux",
    release: "current",
    alias: "images:archlinux",
    variant: "default",
    source: "LXD Images",
    support: "Advanced",
    description: "Rolling-release image for experienced users who manage updates closely.",
    useCases: ["custom stacks", "latest packages", "experimentation"],
  },
  {
    name: "Gentoo Linux (systemd)",
    release: "current",
    alias: "images:gentoo/systemd",
    variant: "systemd",
    source: "LXD Images",
    support: "Advanced",
    description: "Rolling Gentoo image using systemd for users who want fine-grained package control.",
    useCases: ["custom builds", "source-based environments", "advanced Linux work"],
  },
  {
    name: "Gentoo Linux (OpenRC)",
    release: "current",
    alias: "images:gentoo/openrc",
    variant: "openrc",
    source: "LXD Images",
    support: "Advanced",
    description: "Rolling Gentoo image with OpenRC and a source-oriented package workflow.",
    useCases: ["OpenRC systems", "custom toolchains", "advanced development"],
  },
  {
    name: "Oracle Linux 9",
    release: "9",
    alias: "images:oracle/9",
    variant: "default",
    source: "LXD Images",
    support: "Advanced",
    description: "Enterprise Linux option for Oracle-compatible package ecosystems.",
    useCases: ["Oracle tooling", "enterprise compatibility", "testing"],
  },
  {
    name: "Oracle Linux 8",
    release: "8",
    alias: "images:oracle/8",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Oracle Linux 8 base for software requiring the earlier Oracle and RHEL 8 ecosystem.",
    useCases: ["Oracle applications", "RHEL 8 compatibility", "migration staging"],
  },
  {
    name: "openEuler 24.03",
    release: "24.03",
    alias: "images:openeuler/24.03",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Enterprise-oriented openEuler release with an RPM-based package ecosystem.",
    useCases: ["enterprise services", "RPM workloads", "platform testing"],
  },
  {
    name: "openSUSE 16.0",
    release: "16.0",
    alias: "images:opensuse/16.0",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Stable openSUSE release with zypper tooling and a broad server package catalog.",
    useCases: ["web servers", "SUSE-compatible apps", "development"],
  },
  {
    name: "openSUSE Tumbleweed",
    release: "tumbleweed",
    alias: "images:opensuse/tumbleweed",
    variant: "default",
    source: "LXD Images",
    support: "Advanced",
    description: "Rolling openSUSE image for users who need current kernels, compilers and packages.",
    useCases: ["latest toolchains", "rolling development", "package testing"],
  },
  {
    name: "Devuan Excalibur",
    release: "excalibur",
    alias: "images:devuan/excalibur",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Current Devuan image for Debian-style systems that use alternatives to systemd.",
    useCases: ["non-systemd servers", "Debian-compatible apps", "lightweight services"],
  },
  {
    name: "Devuan Daedalus",
    release: "daedalus",
    alias: "images:devuan/daedalus",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Established Devuan release for traditional init and Debian-compatible packages.",
    useCases: ["legacy init workflows", "Debian services", "migration testing"],
  },
  {
    name: "Linux Mint 21.3",
    release: "virginia",
    alias: "images:mint/21.3",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Ubuntu-based Linux Mint image for familiar apt packages and development tooling.",
    useCases: ["development environments", "Ubuntu-compatible apps", "training"],
  },
  {
    name: "ALT Linux p11",
    release: "p11",
    alias: "images:alt/p11",
    variant: "default",
    source: "LXD Images",
    support: "Advanced",
    description: "Stable ALT Linux platform using the RPM ecosystem and APT-RPM tooling.",
    useCases: ["ALT package testing", "RPM services", "specialized Linux workloads"],
  },
  {
    name: "ALT Linux Sisyphus",
    release: "Sisyphus",
    alias: "images:alt/Sisyphus",
    variant: "default",
    source: "LXD Images",
    support: "Advanced",
    description: "Rolling ALT Linux branch for recent packages and experienced administrators.",
    useCases: ["rolling development", "package testing", "custom RPM stacks"],
  },
  {
    name: "Slackware Current",
    release: "current",
    alias: "images:slackware",
    variant: "default",
    source: "LXD Images",
    support: "Advanced",
    description: "Traditional Slackware environment for users who manage services directly.",
    useCases: ["classic Unix workflows", "manual server setups", "Linux training"],
  },
  {
    name: "Void Linux",
    release: "current",
    alias: "images:voidlinux",
    variant: "default",
    source: "LXD Images",
    support: "Advanced",
    description: "Rolling Void Linux image with runit and the XBPS package manager.",
    useCases: ["runit services", "lightweight systems", "rolling development"],
  },
  {
    name: "OpenWrt 25.12",
    release: "25.12",
    alias: "images:openwrt/25.12",
    variant: "default",
    source: "LXD Images",
    support: "Stable",
    description: "Current OpenWrt release for isolated routing and network service workloads.",
    useCases: ["network services", "routing labs", "firewall testing"],
  },
  {
    name: "OpenWrt Snapshot",
    release: "snapshot",
    alias: "images:openwrt/snapshot",
    variant: "default",
    source: "LXD Images",
    support: "Advanced",
    description: "Development OpenWrt snapshot for testing features before a stable release.",
    useCases: ["pre-release network testing", "driver validation", "advanced labs"],
  },
  {
    name: "Kali Linux",
    release: "current",
    alias: "images:kali",
    variant: "default",
    source: "LXD Images",
    support: "Advanced",
    description: "Security-focused distribution for authorized testing only.",
    useCases: ["security labs", "authorized audits", "training"],
  },
];

export const regions = [
  { code: "DE-FRA", city: "Frankfurt", country: "Germany", status: "Operational", latency: "12 ms EU" },
  { code: "US-NYC", city: "New York", country: "United States", status: "Operational", latency: "8 ms US-East" },
  { code: "US-LAX", city: "Los Angeles", country: "United States", status: "Operational", latency: "10 ms US-West" },
  { code: "SG-SIN", city: "Singapore", country: "Singapore", status: "Degraded Performance", latency: "18 ms APAC" },
];

/** Free VPS: one per account, renewed for free each month from the dashboard (no credit used). */
export const FREE_VPS_PLAN_CODE = "free";
export const FREE_VPS = {
  code: FREE_VPS_PLAN_CODE,
  name: "Free VPS",
  /** No new Free VPS can be created while true; existing ones keep renewing. */
  outOfStock: false,
  vcpu: "1 vCPU",
  ram: "256 MB RAM",
  ssd: "3 GB disk",
  traffic: "3 GB traffic per month",
  port: "200 Mbit/s port",
  snapshots: "No snapshots",
  /** Days before the end of the month when "Renew for free" becomes available. */
  renewWindowDays: 7,
  /** Days a stopped free server is kept before deletion. */
  keepStoppedDays: 7,
} as const;

// What customers read next to a system: the "Recommended" one is shown as "Most popular".
export function supportLabel(support: string) {
  return support === "Recommended" ? "Most popular" : support;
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
