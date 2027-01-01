import { PrivacyCard } from "@/components/privacy-choices";
import { locale } from "@/locale";
import { Button, CarbonLink, Column, Grid, InlineNotification, Table, TableBody, TableCell, TableHead, TableHeader, TableRow, Theme, Tile } from "@/components/ui/carbon";
import { Icon } from "@/components/ui/icon";
import { For, createSignal, onCleanup, onMount } from "solid-js";
import { MAIN_CONTENT_ID, SiteFooter, SiteHeader } from "@/components/site/SiteChrome";
import { plans } from "@/data/plans";
import { currentHomeCopy } from "@/lxc-home-i18n";
import { currentLxcCopy } from "@/i18n";
import { StackRails } from "@/components/site/StackRails";
import { normalizeLocale, type KmerLocale } from "@/lib/locales";
import { publicSeo } from "@/lib/seo";
import { currentExtraPortsLabel } from "@/extra-ports-i18n";
import Add16 from "@carbon/icons/es/add/16";
import ChevronRight16 from "@carbon/icons/es/chevron--right/16";
import Chip32 from "@carbon/icons/es/chip/32";
import Currency32 from "@carbon/icons/es/currency/32";
import DataBase32 from "@carbon/icons/es/data--base/32";
import Flash32 from "@carbon/icons/es/flash/32";
import LogoGithub16 from "@carbon/icons/es/logo--github/16";
import Meter32 from "@carbon/icons/es/meter/32";
import Network32 from "@carbon/icons/es/network--3/32";
import Renew32 from "@carbon/icons/es/renew/32";
import Terminal32 from "@carbon/icons/es/terminal/32";
import { setHead } from "@/lib/head";
export default function Home() {
  setHead(() => publicSeo({
      title: locale() === "en" ? "VPS Hosting (LXC): tiny Linux servers from $1.00/month" : `VPS Hosting (LXC): ${currentHomeCopy().startingAt}`,
      description: locale() === "en" ? "Affordable LXC Linux servers for websites, APIs, bots and dev environments. AMD EPYC, SSD, full root and SSH access." : currentHomeCopy().homeLead,
      path: "/",
    }));
  const copy = () => currentHomeCopy();
  const portSpeed = () => (currentLxcCopy() as Record<string, string>).portSpeed;
  const portsLabel = () => currentExtraPortsLabel();
  const [railLocale, setRailLocale] = createSignal<KmerLocale>("en");
  onMount(() => {
    // Read the page language once the page is up, as the source did after hydration.
    const timer = window.setTimeout(() => setRailLocale(normalizeLocale(document.documentElement.lang) || "en"), 0);
    onCleanup(() => window.clearTimeout(timer));
  });

  const features = () => [
    [Chip32, copy().featureCompute, copy().featureComputeBody],
    [DataBase32, copy().featureStorage, copy().featureStorageBody],
    [Terminal32, copy().featureRoot, copy().featureRootBody],
    [Network32, copy().featureNetwork, copy().featureNetworkBody],
    [Meter32, copy().featureSpeed, copy().featureSpeedBody],
    [Renew32, copy().featureSnapshots, copy().featureSnapshotsBody],
    [Flash32, copy().featureFast, copy().featureFastBody],
    [Currency32, copy().featurePrice, copy().featurePriceBody],
  ] as const;

  const comparison = () => [
    [copy().customKernel, copy().no, copy().yes],
    [copy().rootAccess, copy().yes, copy().yes],
    [copy().efficiency, copy().higher, copy().lower],
    [copy().startup, copy().faster, copy().slower],
    [copy().price, copy().lower, copy().higher],
  ];

  return (
    <>
      <SiteHeader />
      <Theme theme="white" class="kh-carbon">
        <main id={MAIN_CONTENT_ID}>
          {/* Hero: light, a short centred title, the starting price, and the Dashboard floating behind. */}
          <section class="kh-hero kh-hero--float kh-carbon" aria-labelledby="home-title">
            <div class="kh-hero__backdrop" aria-hidden="true">
              <img class="kh-hero__float kh-hero__float--overview" src="/product/lxc-overview-960.webp" width={960} height={460} alt="" decoding="async" />
              <img class="kh-hero__float kh-hero__float--terminal" src="/product/lxc-terminal-960.webp" width={960} height={460} alt="" decoding="async" loading="lazy" />
              <img class="kh-hero__float kh-hero__float--instance" src="/product/lxc-instance-960.webp" width={960} height={460} alt="" decoding="async" loading="lazy" />
            </div>
            <div class="kh-hero__inner">
              <h1 id="home-title">{copy().homeTitle}</h1>
              <p class="kh-hero__lead">{copy().homeLead}</p>
              <div class="kh-hero__price-row">
                <span class="kh-hero__price">{copy().startingAt}</span>
              </div>
              <div class="kh-actions">
                <Button data-kh-track="home.deploy_server" href="/deploy" icon={Add16}>
                  {copy().deployServer}
                </Button>
                <Button data-kh-track="home.view_plans" href="/pricing" kind="tertiary" icon={ChevronRight16}>
                  {copy().viewPlans}
                </Button>
              </div>
            </div>
          </section>

          {/* Languages and frameworks that run in a container */}
          <StackRails locale={railLocale()} />

          {/* What is LXC */}
          <section class="kh-band" aria-labelledby="what-title">
            <Grid>
              <Column sm={4} md={8} lg={5}>
                <h2 id="what-title" class="kh-section-heading">
                  {copy().whatIsLxc}
                </h2>
              </Column>
              <Column sm={4} md={8} lg={{ span: 10, offset: 6 }} class="kh-stack">
                <p class="kh-body-long">{copy().lxcDescription}</p>
                <InlineNotification
                  class="kh-notice"
                  kind="info"
                  lowContrast
                  hideCloseButton
                  title=""
                  subtitle={copy().notKvm}
                />
                {/* InlineNotification has a status role and must not contain links. */}
                <CarbonLink data-kh-track="home.not_kvm_link" href="/lxc-vs-kvm" icon={ChevronRight16}>
                  {copy().notKvmLink}
                </CarbonLink>
              </Column>
            </Grid>
          </section>

          {/* Features */}
          <section class="kh-band kh-band--layer" aria-labelledby="features-title">
            <Grid>
              <Column sm={4} md={8} lg={16}>
                <h2 id="features-title" class="kh-section-heading">
                  {copy().featuresTitle}
                </h2>
                <ul class="kh-tile-grid">
                  <For each={features()}>
                    {([icon, title, body]) => (
                      <li>
                        <Tile class="kh-feature">
                          <Icon icon={icon} size={32} />
                          <h3>{title}</h3>
                          <p>{body}</p>
                        </Tile>
                      </li>
                    )}
                  </For>
                </ul>
              </Column>
            </Grid>
          </section>

          {/* Pricing preview */}
          <section class="kh-band" aria-labelledby="pricing-title">
            <Grid>
              <Column sm={4} md={8} lg={16}>
                <h2 id="pricing-title" class="kh-section-heading">
                  {copy().pricingTitle}
                </h2>
              </Column>
              <For each={plans.slice(0, 3)}>{(plan) => (
                <Column sm={4} md={4} lg={5}>
                  <Tile class={plan.recommended ? "kh-plan kh-card--recommended" : "kh-plan"}>
                    <div class="kh-plan__header">
                      <h3>{plan.name}</h3>
                    </div>
                    {plan.recommended ? <span class="kh-ribbon">{copy().mostPopular}</span> : null}
                    <p class="kh-plan__price">
                      ${plan.price}
                      <span>{copy().perMonthShort}</span>
                    </p>
                    <ul class="kh-plan__specs" aria-label={plan.name}>
                      <li>
                        {plan.vcpu} {copy().cpuSpec}
                      </li>
                      <li>
                        {plan.ram} {copy().ramSpec}
                      </li>
                      <li>
                        {plan.ssd} {copy().ssdSpec}
                      </li>
                      <li>
                        {plan.traffic} {copy().trafficSpec}
                      </li>
                      <li>{portsLabel()(plan.ports)}</li>
                      <li>{portSpeed()}</li>
                    </ul>
                    <Button data-kh-track="home.deploy_server_2"
                      href={`/deploy?plan=${plan.code}`}
                      icon={Add16}
                      aria-label={`${copy().deployServer}: ${plan.name}`}
                    >
                      {copy().deployServer}
                    </Button>
                  </Tile>
                </Column>
              )}</For>
              <Column sm={4} md={8} lg={16}>
                <div class="kh-actions">
                  <Button data-kh-track="home.see_all_plans" href="/pricing" kind="tertiary" icon={ChevronRight16}>
                    {copy().seeAllPlans}
                  </Button>
                </div>
              </Column>
            </Grid>
          </section>

          {/* Distributions and network */}
          <section
            class="kh-band kh-band--layer"
            aria-label={`${copy().supportedLinux}, ${copy().networkTitle}`}
          >
            <Grid>
              <Column sm={4} md={4} lg={8}>
                <Tile class="kh-split-tile">
                  <h3>{copy().supportedLinux}</h3>
                  <p>{copy().distrosBody}</p>
                  <div class="kh-actions">
                    <CarbonLink data-kh-track="home.browse_distros" href="/distributions" icon={ChevronRight16}>
                      {copy().browseDistros}
                    </CarbonLink>
                  </div>
                </Tile>
              </Column>
              <Column sm={4} md={4} lg={8}>
                <Tile class="kh-split-tile">
                  <h3>{copy().networkTitle}</h3>
                  <p>{copy().networkBody}</p>
                </Tile>
              </Column>
            </Grid>
          </section>

          {/* LXC vs KVM */}
          <section class="kh-band" aria-labelledby="compare-title">
            <Grid>
              <Column sm={4} md={8} lg={16}>
                <h2 id="compare-title" class="kh-section-heading">
                  {copy().compareTitle}
                </h2>
                <Table
                  class="kh-table"
                  aria-label={copy().compareCaption}
                  size="lg"
                  useZebraStyles={false}
                >
                  <TableHead>
                    <TableRow>
                      <TableHeader scope="col">{copy().feature}</TableHeader>
                      <TableHeader scope="col">LXC</TableHeader>
                      <TableHeader scope="col">KVM</TableHeader>
                    </TableRow>
                  </TableHead>
                  <TableBody>
                    <For each={comparison()}>
                      {([feature, lxc, kvm]) => (
                        <TableRow>
                          <TableCell>{feature}</TableCell>
                          <TableCell>{lxc}</TableCell>
                          <TableCell>{kvm}</TableCell>
                        </TableRow>
                      )}
                    </For>
                  </TableBody>
                </Table>
                <CarbonLink data-kh-track="home.read_comparison" href="/lxc-vs-kvm" icon={ChevronRight16}>
                  {copy().readComparison}
                </CarbonLink>
              </Column>
            </Grid>
          </section>

          {/* Self-hosted edition */}
          <section class="kh-band kh-band--layer" aria-labelledby="selfhost-title">
            <Grid>
              <Column sm={4} md={8} lg={10}>
                <h2 id="selfhost-title" class="kh-section-heading">
                  {copy().selfHostTitle}
                </h2>
                <p class="kh-body-long">{copy().selfHostLead}</p>
                <p class="kh-body-long">{copy().selfHostBody}</p>
                <div class="kh-actions">
                  <Button data-kh-track="home.view_github"
                    kind="tertiary"
                    icon={LogoGithub16}
                    href="https://github.com/toscani-tenekeu/boukarou"
                    target="_blank"
                    rel="noopener noreferrer"
                  >
                    {copy().viewGithub}
                  </Button>
                </div>
              </Column>
            </Grid>
          </section>

          {/* Call to action */}
          <Theme theme="g90">
            <section class="kh-band kh-cta kh-carbon" aria-labelledby="cta-title">
              <Grid>
                <Column sm={4} md={8} lg={10}>
                  <h2 id="cta-title">{copy().readyInMinute}</h2>
                  <p>{copy().readyLead}</p>
                  <div class="kh-actions">
                    <Button data-kh-track="home.deploy_server_3" href="/deploy" icon={Add16}>
                      {copy().deployServer}
                    </Button>
                    <Button data-kh-track="home.view_plans_2" href="/pricing" kind="tertiary" icon={ChevronRight16}>
                      {copy().viewPlans}
                    </Button>
                  </div>
                </Column>
              </Grid>
            </section>
          </Theme>
        </main>
        <PrivacyCard />
      </Theme>
      <SiteFooter />
    </>
  );
}
