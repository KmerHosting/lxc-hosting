import { distributions, FREE_VPS_RAM_MB, type Plan } from "./plans";

// Open-source apps a customer can install on an LXC server, at deploy time or later from the
// dashboard. This file is shared by the browser and the server: metadata only. The install and
// uninstall scripts live in src/lib/server/app-installers.ts.

export type AppCategory =
  | "websites"
  | "productivity"
  | "developer"
  | "automation"
  | "analytics"
  | "communication"
  | "business"
  | "media"
  | "security"
  | "backend";

/** Linux families an installer knows how to handle. Detected from the LXD image alias. */
export type DistroFamily =
  | "ubuntu"
  | "debian"
  | "rhel"
  | "fedora"
  | "alpine"
  | "amazon"
  | "suse"
  | "arch"
  | "mint";

export type AppMethod = "docker-compose" | "installer";

export type CatalogApp = {
  slug: string;
  name: string;
  /** Who publishes the software, shown under the name. */
  provider: string;
  category: AppCategory;
  description: string;
  /** Pinned upstream version installed by KmerHosting. */
  version: string;
  license: string;
  website: string;
  method: AppMethod;
  /** Port the app listens on inside the server; the HTTPS proxy forwards to it. */
  port: number;
  /** Estimated disk space used after install, including container images (GB). */
  diskGb: number;
  /** The install is refused below this amount of RAM. */
  minRamMb: number;
  /** Comfortable amount of RAM; below it the app works but is close to the limit. */
  recommendedRamMb: number;
  families: DistroFamily[];
  /** Longest expected install, used as the install timeout (minutes). */
  installMinutes: number;
  /** Short note shown before installing (first sign-in, limits). */
  notes?: string[];
};

// Docker Engine and Compose come from Docker's own packages on these families.
const DOCKER: DistroFamily[] = ["ubuntu", "debian", "rhel", "fedora", "alpine"];
// Heavy multi-container stacks are only offered where Docker's upstream packages are the reference.
const DOCKER_MAIN: DistroFamily[] = ["ubuntu", "debian", "rhel", "fedora"];

export const APP_CATALOG: CatalogApp[] = [
  {
    slug: "wordpress",
    name: "WordPress",
    provider: "WordPress.org",
    category: "websites",
    description: "The most used CMS for websites and blogs, with thousands of themes and plugins.",
    version: "7.1.5",
    license: "GPL-2.0",
    website: "https://wordpress.org",
    method: "docker-compose",
    port: 8101,
    diskGb: 1.5,
    minRamMb: 512,
    recommendedRamMb: 1024,
    families: DOCKER,
    installMinutes: 15,
    notes: ["Open the link to create the administrator account."],
  },
  {
    slug: "ghost",
    name: "Ghost",
    provider: "Ghost Foundation",
    category: "websites",
    description: "Publishing platform for blogs, newsletters and paid memberships.",
    version: "6.79.0",
    license: "MIT",
    website: "https://ghost.org",
    method: "docker-compose",
    port: 8102,
    diskGb: 2,
    minRamMb: 1024,
    recommendedRamMb: 2048,
    families: DOCKER,
    installMinutes: 15,
    notes: ["Create the owner account at /ghost on your app address."],
  },
  {
    slug: "joomla",
    name: "Joomla",
    provider: "Open Source Matters",
    category: "websites",
    description: "Flexible CMS for websites, portals and community sites.",
    version: "6.2.0",
    license: "GPL-2.0",
    website: "https://www.joomla.org",
    method: "docker-compose",
    port: 8103,
    diskGb: 1.5,
    minRamMb: 512,
    recommendedRamMb: 1024,
    families: DOCKER,
    installMinutes: 15,
    notes: ["The database settings are in the sign-in details; the web installer asks for them."],
  },
  {
    slug: "drupal",
    name: "Drupal",
    provider: "Drupal Association",
    category: "websites",
    description: "Enterprise CMS for structured content and large websites.",
    version: "11.4.14",
    license: "GPL-2.0",
    website: "https://www.drupal.org",
    method: "docker-compose",
    port: 8104,
    diskGb: 1.5,
    minRamMb: 512,
    recommendedRamMb: 1024,
    families: DOCKER,
    installMinutes: 15,
    notes: ["The database settings are in the sign-in details; the web installer asks for them."],
  },
  {
    slug: "nextcloud",
    name: "Nextcloud",
    provider: "Nextcloud GmbH",
    category: "productivity",
    description: "Files, calendar, contacts and collaboration in your own cloud.",
    version: "35.0.3",
    license: "AGPL-3.0",
    website: "https://nextcloud.com",
    method: "docker-compose",
    port: 8105,
    diskGb: 3,
    minRamMb: 1024,
    recommendedRamMb: 2048,
    families: DOCKER,
    installMinutes: 20,
    notes: ["The first password is in the sign-in details."],
  },
  {
    slug: "classeur",
    name: "Classeur",
    provider: "Toscani Tenekeu",
    category: "productivity",
    description: "Web file manager for Linux servers: browse, edit, upload and archive files.",
    version: "1.0.2",
    license: "MIT",
    website: "https://github.com/toscani-tenekeu/classeur",
    method: "installer",
    port: 7080,
    diskGb: 0.5,
    minRamMb: 256,
    recommendedRamMb: 512,
    families: ["ubuntu", "debian", "rhel", "fedora", "alpine", "amazon", "suse", "arch", "mint"],
    installMinutes: 15,
    notes: ["Gives full access to the server files.", "The first password is in the sign-in details."],
  },
  {
    slug: "balai",
    name: "Balai",
    provider: "Toscani Tenekeu",
    category: "developer",
    description: "Server care panel: disk and memory health, package updates, large files and cleanup.",
    version: "1.1.0",
    license: "MIT",
    website: "https://github.com/toscani-tenekeu/balai",
    method: "installer",
    port: 7070,
    diskGb: 0.5,
    minRamMb: 256,
    recommendedRamMb: 512,
    families: ["ubuntu", "debian", "rhel", "fedora", "alpine", "amazon", "suse", "arch", "mint"],
    installMinutes: 15,
    notes: ["Can install updates and delete files on the server.", "The first password is in the sign-in details."],
  },
  {
    slug: "bookstack",
    name: "BookStack",
    provider: "Dan Brown",
    category: "productivity",
    description: "Simple wiki and documentation platform organised in books and pages.",
    version: "26.09.3",
    license: "MIT",
    website: "https://www.bookstackapp.com",
    method: "docker-compose",
    port: 8131,
    diskGb: 1.5,
    minRamMb: 512,
    recommendedRamMb: 1024,
    families: DOCKER,
    installMinutes: 15,
    notes: ["The first sign-in is admin@admin.com / password. Change both right away."],
  },
  {
    slug: "wikijs",
    name: "Wiki.js",
    provider: "Requarks",
    category: "productivity",
    description: "Modern wiki with a Markdown editor, search and access control.",
    version: "2.5.317",
    license: "AGPL-3.0",
    website: "https://js.wiki",
    method: "docker-compose",
    port: 8130,
    diskGb: 1.5,
    minRamMb: 512,
    recommendedRamMb: 1024,
    families: DOCKER,
    installMinutes: 15,
    notes: ["Open the link to create the administrator account."],
  },
  {
    slug: "vikunja",
    name: "Vikunja",
    provider: "Vikunja",
    category: "productivity",
    description: "To-do lists, kanban boards and project planning.",
    version: "2.8.0",
    license: "AGPL-3.0",
    website: "https://vikunja.io",
    method: "docker-compose",
    port: 8135,
    diskGb: 0.5,
    minRamMb: 256,
    recommendedRamMb: 512,
    families: DOCKER,
    installMinutes: 10,
    notes: ["The first account you register becomes the administrator. Do it right after the install."],
  },
  {
    slug: "memos",
    name: "Memos",
    provider: "Memos",
    category: "productivity",
    description: "Lightweight note-taking for quick notes and a private timeline.",
    version: "26.11.3",
    license: "MIT",
    website: "https://usememos.com",
    method: "docker-compose",
    port: 8136,
    diskGb: 0.5,
    minRamMb: 256,
    recommendedRamMb: 512,
    families: DOCKER,
    installMinutes: 10,
    notes: ["The first account you register becomes the administrator. Do it right after the install."],
  },
  {
    slug: "freshrss",
    name: "FreshRSS",
    provider: "FreshRSS",
    category: "productivity",
    description: "Fast RSS and Atom feed reader that you host yourself.",
    version: "1.31.0",
    license: "AGPL-3.0",
    website: "https://freshrss.org",
    method: "docker-compose",
    port: 8134,
    diskGb: 0.5,
    minRamMb: 256,
    recommendedRamMb: 512,
    families: DOCKER,
    installMinutes: 10,
    notes: ["Open the link to create the administrator account."],
  },
  {
    slug: "gitea",
    name: "Gitea",
    provider: "Gitea",
    category: "developer",
    description: "Lightweight Git hosting with pull requests, issues and CI.",
    version: "28.4.0",
    license: "MIT",
    website: "https://about.gitea.com",
    method: "docker-compose",
    port: 8106,
    diskGb: 1,
    minRamMb: 512,
    recommendedRamMb: 1024,
    families: DOCKER,
    installMinutes: 10,
    notes: ["Open the link to create the administrator account."],
  },
  {
    slug: "gitlab",
    name: "GitLab CE",
    provider: "GitLab Inc.",
    category: "developer",
    description: "Complete DevOps platform: Git, merge requests, CI/CD and registry.",
    version: "19.6.2",
    license: "MIT",
    website: "https://about.gitlab.com",
    method: "docker-compose",
    port: 8107,
    diskGb: 10,
    minRamMb: 4096,
    recommendedRamMb: 8192,
    families: DOCKER_MAIN,
    installMinutes: 40,
    notes: ["Takes several minutes to start.", "The first password is in the sign-in details."],
  },
  {
    slug: "code-server",
    name: "code-server",
    provider: "Coder",
    category: "developer",
    description: "VS Code in the browser, running on your server.",
    version: "4.146.0",
    license: "MIT",
    website: "https://coder.com",
    method: "docker-compose",
    port: 8133,
    diskGb: 2,
    minRamMb: 1024,
    recommendedRamMb: 2048,
    families: DOCKER,
    installMinutes: 15,
    notes: ["The first password is in the sign-in details."],
  },
  {
    slug: "portainer",
    name: "Portainer CE",
    provider: "Portainer.io",
    category: "developer",
    description: "Web interface to manage Docker containers, images and volumes.",
    version: "2.45.4",
    license: "Zlib",
    website: "https://www.portainer.io",
    method: "docker-compose",
    port: 8128,
    diskGb: 1,
    minRamMb: 512,
    recommendedRamMb: 512,
    families: DOCKER,
    installMinutes: 10,
    notes: ["Create the administrator within 5 minutes of the install, or restart Portainer."],
  },
  {
    slug: "coolify",
    name: "Coolify",
    provider: "coolLabs",
    category: "developer",
    description: "Self-hosted platform to deploy apps, databases and services.",
    version: "4.7.9",
    license: "Apache-2.0",
    website: "https://coolify.io",
    method: "installer",
    port: 8000,
    diskGb: 8,
    minRamMb: 2048,
    recommendedRamMb: 4096,
    families: ["ubuntu", "debian", "rhel", "fedora"],
    installMinutes: 30,
    notes: ["The first account you register becomes the administrator. Do it right after the install."],
  },
  {
    slug: "supabase",
    name: "Supabase",
    provider: "Supabase Inc.",
    category: "backend",
    description: "Postgres backend with auth, storage, realtime, edge functions and Studio.",
    version: "1.26.08",
    license: "Apache-2.0",
    website: "https://supabase.com",
    method: "docker-compose",
    port: 8111,
    diskGb: 10,
    minRamMb: 4096,
    recommendedRamMb: 8192,
    families: DOCKER_MAIN,
    installMinutes: 40,
    notes: ["The keys and passwords are in the sign-in details."],
  },
  {
    slug: "directus",
    name: "Directus",
    provider: "Monospace Inc.",
    category: "backend",
    description: "Headless CMS and instant REST and GraphQL API for your data.",
    version: "12.7.0",
    license: "BSL-1.1",
    website: "https://directus.io",
    method: "docker-compose",
    port: 8113,
    diskGb: 1.5,
    minRamMb: 1024,
    recommendedRamMb: 1024,
    families: DOCKER,
    installMinutes: 15,
    notes: ["The first password is in the sign-in details."],
  },
  {
    slug: "nocodb",
    name: "NocoDB",
    provider: "NocoDB Inc.",
    category: "backend",
    description: "Airtable-style spreadsheets on top of a real database.",
    version: "2026.11.0",
    license: "Sustainable Use",
    website: "https://nocodb.com",
    method: "docker-compose",
    port: 8114,
    diskGb: 1.5,
    minRamMb: 512,
    recommendedRamMb: 1024,
    families: DOCKER,
    installMinutes: 10,
    notes: ["The first account you register becomes the administrator. Do it right after the install."],
  },
  {
    slug: "baserow",
    name: "Baserow",
    provider: "Baserow B.V.",
    category: "backend",
    description: "No-code database and application builder.",
    version: "2.4.3",
    license: "MIT",
    website: "https://baserow.io",
    method: "docker-compose",
    port: 8115,
    diskGb: 4,
    minRamMb: 2048,
    recommendedRamMb: 4096,
    families: DOCKER,
    installMinutes: 25,
    notes: ["The first account you register becomes the administrator. Do it right after the install."],
  },
  {
    slug: "appsmith",
    name: "Appsmith",
    provider: "Appsmith Inc.",
    category: "backend",
    description: "Build internal tools and admin panels on your APIs and databases.",
    version: "2.7.2",
    license: "Apache-2.0",
    website: "https://www.appsmith.com",
    method: "docker-compose",
    port: 8116,
    diskGb: 6,
    minRamMb: 4096,
    recommendedRamMb: 8192,
    families: DOCKER_MAIN,
    installMinutes: 30,
    notes: ["The first account you register becomes the administrator. Do it right after the install."],
  },
  {
    slug: "n8n",
    name: "n8n",
    provider: "n8n GmbH",
    category: "automation",
    description: "Workflow automation with hundreds of integrations and AI nodes.",
    version: "2.49.8",
    license: "Sustainable Use",
    website: "https://n8n.io",
    method: "docker-compose",
    port: 8108,
    diskGb: 2,
    minRamMb: 1024,
    recommendedRamMb: 2048,
    families: DOCKER,
    installMinutes: 15,
    notes: ["Open the link to create the administrator account."],
  },
  {
    slug: "flowise",
    name: "Flowise",
    provider: "FlowiseAI",
    category: "automation",
    description: "Visual builder for AI agents and LLM workflows.",
    version: "3.1.4",
    license: "Apache-2.0",
    website: "https://flowiseai.com",
    method: "docker-compose",
    port: 8109,
    diskGb: 3,
    minRamMb: 1024,
    recommendedRamMb: 2048,
    families: DOCKER,
    installMinutes: 20,
    notes: ["Open the link to create the administrator account."],
  },
  {
    slug: "open-webui",
    name: "Open WebUI",
    provider: "Open WebUI",
    category: "automation",
    description: "Chat interface for OpenAI-compatible APIs and local models.",
    version: "0.13.5",
    license: "BSD-3-Clause",
    website: "https://openwebui.com",
    method: "docker-compose",
    port: 8132,
    diskGb: 6,
    minRamMb: 2048,
    recommendedRamMb: 4096,
    families: DOCKER_MAIN,
    installMinutes: 30,
    notes: ["The first account you register becomes the administrator. Do it right after the install.", "AI models are not included."],
  },
  {
    slug: "uptime-kuma",
    name: "Uptime Kuma",
    provider: "Louis Lam",
    category: "analytics",
    description: "Uptime monitoring for websites, APIs and ports, with status pages.",
    version: "2.5.12",
    license: "MIT",
    website: "https://uptime.kuma.pet",
    method: "docker-compose",
    port: 8110,
    diskGb: 1,
    minRamMb: 512,
    recommendedRamMb: 512,
    families: DOCKER,
    installMinutes: 10,
    notes: ["Open the link to create the administrator account."],
  },
  {
    slug: "grafana",
    name: "Grafana",
    provider: "Grafana Labs",
    category: "analytics",
    description: "Dashboards and alerts for metrics, logs and databases.",
    version: "13.0.2",
    license: "AGPL-3.0",
    website: "https://grafana.com",
    method: "docker-compose",
    port: 8124,
    diskGb: 1,
    minRamMb: 512,
    recommendedRamMb: 1024,
    families: DOCKER,
    installMinutes: 10,
    notes: ["The first password is in the sign-in details."],
  },
  {
    slug: "metabase",
    name: "Metabase",
    provider: "Metabase Inc.",
    category: "analytics",
    description: "Business intelligence: questions, charts and dashboards on your data.",
    version: "0.65.7",
    license: "AGPL-3.0",
    website: "https://www.metabase.com",
    method: "docker-compose",
    port: 8123,
    diskGb: 2,
    minRamMb: 2048,
    recommendedRamMb: 4096,
    families: DOCKER,
    installMinutes: 20,
    notes: ["Open the link to create the administrator account."],
  },
  {
    slug: "plausible",
    name: "Plausible CE",
    provider: "Plausible Insights",
    category: "analytics",
    description: "Privacy-friendly web analytics without cookies.",
    version: "3.2.2",
    license: "AGPL-3.0",
    website: "https://plausible.io",
    method: "docker-compose",
    port: 8117,
    diskGb: 4,
    minRamMb: 2048,
    recommendedRamMb: 4096,
    families: DOCKER_MAIN,
    installMinutes: 25,
    notes: ["The first account you register becomes the administrator. Do it right after the install."],
  },
  {
    slug: "umami",
    name: "Umami",
    provider: "Umami Software",
    category: "analytics",
    description: "Simple, privacy-focused web analytics.",
    version: "3.5.0",
    license: "MIT",
    website: "https://umami.is",
    method: "docker-compose",
    port: 8118,
    diskGb: 1.5,
    minRamMb: 512,
    recommendedRamMb: 1024,
    families: DOCKER,
    installMinutes: 15,
    notes: ["The first sign-in is admin / umami. Change the password right away."],
  },
  {
    slug: "matomo",
    name: "Matomo",
    provider: "InnoCraft",
    category: "analytics",
    description: "Full web analytics platform, a Google Analytics alternative.",
    version: "5.14.3",
    license: "GPL-3.0",
    website: "https://matomo.org",
    method: "docker-compose",
    port: 8119,
    diskGb: 2,
    minRamMb: 1024,
    recommendedRamMb: 2048,
    families: DOCKER,
    installMinutes: 15,
    notes: ["The database settings are in the sign-in details; the web installer asks for them."],
  },
  {
    slug: "mattermost",
    name: "Mattermost",
    provider: "Mattermost Inc.",
    category: "communication",
    description: "Team chat with channels, threads, calls and integrations.",
    version: "12.1.0",
    license: "AGPL-3.0",
    website: "https://mattermost.com",
    method: "docker-compose",
    port: 8120,
    diskGb: 3,
    minRamMb: 2048,
    recommendedRamMb: 4096,
    families: DOCKER,
    installMinutes: 20,
    notes: ["The first account you register becomes the administrator. Do it right after the install."],
  },
  {
    slug: "rocketchat",
    name: "Rocket.Chat",
    provider: "Rocket.Chat Technologies",
    category: "communication",
    description: "Team and customer communication with omnichannel support.",
    version: "8.9.1",
    license: "MIT",
    website: "https://www.rocket.chat",
    method: "docker-compose",
    port: 8121,
    diskGb: 4,
    minRamMb: 2048,
    recommendedRamMb: 4096,
    families: DOCKER_MAIN,
    installMinutes: 25,
    notes: ["Open the link to create the administrator account."],
  },
  {
    slug: "listmonk",
    name: "listmonk",
    provider: "Zerodha",
    category: "communication",
    description: "Newsletter and mailing list manager. Bring your own SMTP server.",
    version: "6.2.0",
    license: "AGPL-3.0",
    website: "https://listmonk.app",
    method: "docker-compose",
    port: 8129,
    diskGb: 1,
    minRamMb: 512,
    recommendedRamMb: 1024,
    families: DOCKER,
    installMinutes: 10,
    notes: ["Open the link to create the administrator account.", "Then add your SMTP server."],
  },
  {
    slug: "odoo",
    name: "Odoo Community",
    provider: "Odoo S.A.",
    category: "business",
    description: "Business apps: CRM, sales, invoicing, inventory, website and more.",
    version: "19.0",
    license: "LGPL-3.0",
    website: "https://www.odoo.com",
    method: "docker-compose",
    port: 8122,
    diskGb: 3,
    minRamMb: 2048,
    recommendedRamMb: 4096,
    families: DOCKER,
    installMinutes: 20,
    notes: ["Open the link to create the first database. The master password is in the sign-in details."],
  },
  {
    slug: "vaultwarden",
    name: "Vaultwarden",
    provider: "Vaultwarden community",
    category: "security",
    description: "Password manager server compatible with the Bitwarden apps.",
    version: "1.37.5",
    license: "AGPL-3.0",
    website: "https://github.com/dani-garcia/vaultwarden",
    method: "docker-compose",
    port: 8125,
    diskGb: 0.5,
    minRamMb: 256,
    recommendedRamMb: 512,
    families: DOCKER,
    installMinutes: 10,
    notes: ["Create your account, then turn off sign-ups on the admin page. Its token is in the sign-in details."],
  },
  {
    slug: "jellyfin",
    name: "Jellyfin",
    provider: "Jellyfin project",
    category: "media",
    description: "Media server for your films, series, music and photos.",
    version: "12.4",
    license: "GPL-2.0",
    website: "https://jellyfin.org",
    method: "docker-compose",
    port: 8126,
    diskGb: 3,
    minRamMb: 2048,
    recommendedRamMb: 4096,
    families: DOCKER,
    installMinutes: 15,
    notes: ["Photos and media files take extra space.", "No hardware transcoding on LXC plans."],
  },
  {
    slug: "immich",
    name: "Immich",
    provider: "FUTO",
    category: "media",
    description: "Photo and video backup with mobile apps, albums and search.",
    version: "3.4.2",
    license: "AGPL-3.0",
    website: "https://immich.app",
    method: "docker-compose",
    port: 2283,
    diskGb: 8,
    minRamMb: 4096,
    recommendedRamMb: 6144,
    families: DOCKER_MAIN,
    installMinutes: 30,
    notes: ["Photos and media files take extra space.", "The first account you register becomes the administrator. Do it right after the install."],
  },
];

export const APP_CATEGORY_ORDER: AppCategory[] = [
  "websites",
  "productivity",
  "developer",
  "backend",
  "automation",
  "analytics",
  "communication",
  "business",
  "security",
  "media",
];

export function findApp(slug: string | null | undefined) {
  return APP_CATALOG.find((app) => app.slug === slug) || null;
}

/** Linux family of a catalog distribution, from its LXD image alias. Null when no installer supports it. */
export function distroFamily(distributionName: string): DistroFamily | null {
  const alias = distributions.find((item) => item.name === distributionName)?.alias || "";
  if (/^ubuntu:/.test(alias)) return "ubuntu";
  if (/^images:debian\/(11|12|13)$/.test(alias)) return "debian";
  if (/^images:(rockylinux|almalinux|centos|oracle)\//.test(alias)) return "rhel";
  if (/^images:fedora\//.test(alias)) return "fedora";
  if (/^images:alpine\/3\./.test(alias)) return "alpine";
  if (/^images:amazonlinux\//.test(alias)) return "amazon";
  if (/^images:opensuse\//.test(alias)) return "suse";
  if (alias === "images:archlinux") return "arch";
  if (/^images:mint\//.test(alias)) return "mint";
  return null;
}

export function appSupportsDistribution(app: CatalogApp, distributionName: string) {
  const family = distroFamily(distributionName);
  return Boolean(family && app.families.includes(family));
}

const FAMILY_LABEL: Record<DistroFamily, string> = {
  ubuntu: "Ubuntu",
  debian: "Debian 11-13",
  rhel: "Rocky, AlmaLinux, CentOS Stream, Oracle Linux",
  fedora: "Fedora",
  alpine: "Alpine 3.x",
  amazon: "Amazon Linux",
  suse: "openSUSE",
  arch: "Arch Linux",
  mint: "Linux Mint",
};

/** Human list of the Linux families an app supports, for the catalog cards. */
export function supportedFamiliesLabel(app: CatalogApp) {
  return app.families.map((family) => FAMILY_LABEL[family]).join(", ");
}

/** Distribution names (from the catalog) an app can be installed on. */
export function supportedDistributionNames(app: CatalogApp) {
  return distributions
    .filter((distribution) => appSupportsDistribution(app, distribution.name))
    .map((distribution) => distribution.name);
}

export type PlanResources = { ramMb: number; diskGb: number };

// Same values as public.yts_plans (ram_mb, disk_gb).
export const PLAN_RESOURCES: Record<Plan["code"], PlanResources> = {
  t512: { ramMb: 512, diskGb: 10 },
  t1g: { ramMb: 1024, diskGb: 20 },
  t2g: { ramMb: 2048, diskGb: 30 },
  t4g: { ramMb: 4096, diskGb: 50 },
  t8g: { ramMb: 8192, diskGb: 100 },
  t12g: { ramMb: 12288, diskGb: 120 },
  t16g: { ramMb: 16384, diskGb: 150 },
};

/** The Free VPS: same rules, smaller server. */
export const FREE_VPS_RESOURCES: PlanResources = { ramMb: FREE_VPS_RAM_MB, diskGb: 3 };

/** Disk the operating system and package caches keep for themselves (GB). */
export const OS_RESERVED_GB = 2;

export type AppFit = "safe" | "tight" | "blocked";

/**
 * Whether an app fits a server: "blocked" below the minimum RAM or without room for the app,
 * "tight" when it runs but below the recommended RAM or with little disk left for its data.
 * `freeDiskGb` (from live metrics) replaces the plan disk when known.
 */
export function appFit(app: CatalogApp, resources: PlanResources & { freeDiskGb?: number | null }): AppFit {
  const available =
    typeof resources.freeDiskGb === "number" && Number.isFinite(resources.freeDiskGb)
      ? resources.freeDiskGb
      : resources.diskGb - OS_RESERVED_GB;
  if (resources.ramMb < app.minRamMb || available < app.diskGb) return "blocked";
  if (resources.ramMb < app.recommendedRamMb || available < app.diskGb * 2) return "tight";
  return "safe";
}

export function formatRam(mb: number) {
  return mb >= 1024 ? `${Number((mb / 1024).toFixed(1))} GB` : `${mb} MB`;
}

export function formatDisk(gb: number) {
  return gb < 1 ? `${Math.round(gb * 1024)} MB` : `${Number(gb.toFixed(1))} GB`;
}

/** Smallest plan an app is safe on, used to suggest an upgrade. */
export function smallestSafePlan(app: CatalogApp): Plan["code"] | null {
  const codes = Object.keys(PLAN_RESOURCES) as Plan["code"][];
  return codes.find((code) => appFit(app, PLAN_RESOURCES[code]) === "safe") || null;
}

/**
 * What happens to an app's own settings when its address changes (Apps tab, "Change address"):
 * - "auto": the app stores its address; KmerHosting updates it and restarts the app.
 * - "none": the app does not store its address and works on the new one as is.
 * - "manual": the app keeps its address in a setting only its administrator can change.
 * The scripts are in src/lib/server/app-installers.ts (buildReconfigureScript).
 */
export type AddressUpdate = "auto" | "none" | "manual";

export const APP_ADDRESS_UPDATE: Record<string, AddressUpdate> = {
  wordpress: "auto",
  ghost: "auto",
  joomla: "none",
  drupal: "none",
  nextcloud: "auto",
  classeur: "auto",
  balai: "auto",
  bookstack: "auto",
  wikijs: "auto",
  vikunja: "auto",
  memos: "none",
  freshrss: "auto",
  gitea: "auto",
  gitlab: "auto",
  "code-server": "none",
  portainer: "none",
  coolify: "manual",
  supabase: "auto",
  directus: "auto",
  nocodb: "auto",
  baserow: "auto",
  appsmith: "none",
  n8n: "auto",
  flowise: "auto",
  "open-webui": "auto",
  "uptime-kuma": "none",
  grafana: "auto",
  metabase: "auto",
  plausible: "auto",
  umami: "none",
  matomo: "auto",
  mattermost: "auto",
  rocketchat: "auto",
  listmonk: "auto",
  odoo: "none",
  vaultwarden: "auto",
  jellyfin: "auto",
  immich: "none",
};

export function appAddressUpdate(slug: string): AddressUpdate {
  return APP_ADDRESS_UPDATE[slug] || "manual";
}
