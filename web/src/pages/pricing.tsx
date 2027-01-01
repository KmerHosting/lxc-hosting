import { locale } from "@/locale";
import { For } from "solid-js";
import { Button, InlineNotification, Table, TableBody, TableCell, TableHead, TableHeader, TableRow, Tag, Tile } from "@/components/ui/carbon";
import { SiteHeader, SiteFooter } from "@/components/site/SiteChrome";
import { plans } from "@/data/plans";
import { CarbonPage, PageHero, PageSection } from "@/components/site/Page";
import { publicSeo, SITE_URL, SITE_NAME } from "@/lib/seo";
import { normalizeLocale } from "@/lib/locales";
import { lxcCopy } from "@/i18n";
import { currentMiscCopy } from "@/lxc-misc-i18n";
import { currentExtraPortsLabel } from "@/extra-ports-i18n";
import Add16 from "@carbon/icons/es/add/16";
import LogoGithub16 from "@carbon/icons/es/logo--github/16";
import { setHead } from "@/lib/head";
const OFFERS_JSON_LD = JSON.stringify({
  "@context": "https://schema.org",
  "@type": "ItemList",
  itemListElement: [
    ...plans.map((p, i) => ({
      "@type": "ListItem",
      position: i + 1,
      item: {
        "@type": "Product",
        name: `${SITE_NAME} ${p.name}`,
        description: `LXC Linux server — ${p.vcpu} vCPU, ${p.ram} RAM, ${p.ssd} SSD, ${p.traffic} traffic.`,
        brand: { "@type": "Brand", name: SITE_NAME },
        offers: {
          "@type": "Offer",
          price: p.price.toFixed(2),
          priceCurrency: "USD",
          url: `${SITE_URL}/pricing`,
          availability: "https://schema.org/InStock",
        },
      },
    })),
    {
      "@type": "ListItem",
      position: plans.length + 1,
      item: {
        "@type": "SoftwareApplication",
        name: "Boukarou",
        applicationCategory: "ServerApplication",
        operatingSystem: "Ubuntu",
        offers: {
          "@type": "Offer",
          price: "0.00",
          priceCurrency: "USD",
          url: "https://github.com/toscani-tenekeu/boukarou",
        },
      },
    },
  ],
});

export default function Pricing() {
  setHead(() => publicSeo({
      title: locale() === "en" ? "Pricing — VPS Hosting (LXC)" : `${lxcCopy(locale()).pricing} — VPS Hosting (LXC)`,
      description: locale() === "en" ? "Run Boukarou, the free self-hosted edition, for $0 forever, or choose one of seven hosted LXC plans from $1.00/month." : lxcCopy(locale()).pricingLead,
      path: "/pricing",
    }));
  const copy = () => lxcCopy(locale()) as Record<string, string>;
  const misc = () => currentMiscCopy();
  const extraPorts = () => currentExtraPortsLabel();
  return (
    <>
      <SiteHeader />
      <CarbonPage>
        <script type="application/ld+json" innerHTML={OFFERS_JSON_LD} />
        <PageHero title={copy().pricing} lead={copy().pricingLead} />

        <PageSection>
          <div class="kh-plan-grid">
            <Tile class="kh-card kh-plan">
              <div class="kh-card__header">
                <h3>Boukarou</h3>
                <Tag type="green">{copy().selfHosted}</Tag>
              </div>
              <p class="kh-plan__price">
                $0
                <span> {copy().forever}</span>
              </p>
              <ul class="kh-card__list">
                <li>{copy().yourResources}</li>
                <li>{copy().unlimitedContainers}</li>
                <li>{copy().supportedDistributions}</li>
                <li>{copy().flexibleResources}</li>
                <li>{copy().localAuth}</li>
                <li>{copy().noPlatformServices}</li>
                <li>{copy().mitLicensed}</li>
              </ul>
              <Button data-kh-track="pricing.view_github"
                kind="tertiary"
                icon={LogoGithub16}
                href="https://github.com/toscani-tenekeu/boukarou"
                target="_blank"
                rel="noopener noreferrer"
              >
                {copy().viewGithub}
              </Button>
            </Tile>
            <For each={plans}>{(p) => (
              <Tile
               
                class={
                  p.recommended ? "kh-card kh-plan kh-card--recommended" : "kh-card kh-plan"
                }
              >
                <div class="kh-card__header">
                  <h3>{p.name}</h3>
                </div>
                {p.recommended ? <span class="kh-ribbon">{copy().mostPopular}</span> : null}
                <p class="kh-plan__price">
                  ${p.price}
                  <span>{copy().perMonth}</span>
                </p>
                <ul class="kh-card__list">
                  <li>
                    {p.vcpu} {copy().vcpu} AMD EPYC
                  </li>
                  <li>
                    {p.ram} {copy().ram} DDR4
                  </li>
                  <li>
                    {p.ssd} {copy().ssd}
                  </li>
                  <li>{copy().sharedIpv4}</li>
                  <li>{copy().linuxOs}</li>
                  <li>{copy().portSpeed}</li>
                  <li>
                    {p.traffic} {copy().traffic.toLowerCase()}
                  </li>
                  <li>{extraPorts()(p.ports)}</li>
                  <li>{copy().fullSsh}</li>
                  <li>{copy().rootAccess}</li>
                  <li>{copy().virtualization}: LXC</li>
                  <li>
                    {p.snapshots} snapshot{p.snapshots > 1 ? "s" : ""}
                  </li>
                </ul>
                <Button data-kh-track="pricing.deploy_server" href="/deploy"
                  // Carbon's polymorphic typing does not know TanStack's search prop.
                  {...({ search: { plan: p.code } } as object)}
                  icon={Add16}
                >
                  {copy().deployServer}
                </Button>
              </Tile>
            )}</For>
          </div>
          <InlineNotification
            class="kh-notice"
            kind="info"
            lowContrast
            hideCloseButton
            title={misc().storageTitle}
            subtitle={misc().storageBody}
          />
        </PageSection>

        <PageSection layer>
          <h2 class="kh-section-heading">{copy().planComparison}</h2>
          <Table
            class="kh-table"
            aria-label={copy().planComparison}
            size="lg"
            useZebraStyles={false}
          >
            <TableHead>
              <TableRow>
                <TableHeader scope="col">{copy().plan}</TableHeader>
                <TableHeader scope="col">{copy().price}</TableHeader>
                <TableHeader scope="col">{copy().vcpu}</TableHeader>
                <TableHeader scope="col">{copy().ram}</TableHeader>
                <TableHeader scope="col">{copy().ssd}</TableHeader>
                <TableHeader scope="col">{copy().traffic}</TableHeader>
                <TableHeader scope="col">{copy().snapshots}</TableHeader>
              </TableRow>
            </TableHead>
            <TableBody>
              <TableRow>
                <TableCell>{copy().selfHostedCommunity}</TableCell>
                <TableCell>$0 {copy().forever}</TableCell>
                <TableCell colSpan={5}>{copy().unlimitedByPlan}</TableCell>
              </TableRow>
              <For each={plans}>{(p) => (
                <TableRow>
                  <TableCell>{p.name}</TableCell>
                  <TableCell>
                    ${p.price}
                    {copy().monthShort}
                  </TableCell>
                  <TableCell>{p.vcpu}</TableCell>
                  <TableCell>{p.ram}</TableCell>
                  <TableCell>{p.ssd}</TableCell>
                  <TableCell>{p.traffic}</TableCell>
                  <TableCell>{p.snapshots}</TableCell>
                </TableRow>
              )}</For>
            </TableBody>
          </Table>
        </PageSection>

        <PageSection>
          <div class="kh-card-grid kh-card-grid--wide">
            <Tile class="kh-card">
              <h3>{copy().whatNotDo}</h3>
              <ul class="kh-card__list">
                <li>{copy().noCustomKernel}</li>
                <li>{copy().noWindows}</li>
                <li>{copy().noNested}</li>
                <li>{copy().noDesktop}</li>
              </ul>
            </Tile>
            <Tile class="kh-card">
              <h3>{copy().billingFaq}</h3>
              <p>
                <strong>{copy().cancelQuestion}</strong> {copy().cancelAnswer}
              </p>
              <p>
                <strong>{copy().currencyQuestion}</strong> {copy().currencyAnswer}
              </p>
              <p>
                <strong>{copy().feesQuestion}</strong> {copy().feesAnswer}
              </p>
            </Tile>
          </div>
        </PageSection>
      </CarbonPage>
      <SiteFooter />
    </>
  );
}
