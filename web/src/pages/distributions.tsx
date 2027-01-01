import { locale } from "@/locale";
import { For } from "solid-js";
import { Button, Tile } from "@/components/ui/carbon";
import { StatusDot } from "@/components/dashboard/ui";
import { SiteHeader, SiteFooter } from "@/components/site/SiteChrome";
import { distributions, supportLabel } from "@/data/plans";
import { CarbonPage, PageHero, PageSection } from "@/components/site/Page";
import { publicSeo } from "@/lib/seo";
import { currentPublicCopy } from "@/lxc-public-i18n";
import Add16 from "@carbon/icons/es/add/16";
import { say } from "@/portal-text";
import { useInstallable } from "@/lib/hosts";
import { setHead } from "@/lib/head";
export default function DistributionsPage() {
  setHead(() => publicSeo({
      title: locale() === "en" ? "Available Linux distributions — KmerHosting" : `${currentPublicCopy().copy.distributions.title} — KmerHosting`,
      description: locale() === "en" ? "Linux container images available on KmerHosting with release details, LXD aliases and common use cases." : currentPublicCopy().copy.distributions.lead,
      path: "/distributions",
    }));
  const installable = useInstallable();
  const copy = () => currentPublicCopy().copy;
  const c = () => copy().distributions;
  return (
    <>
      <SiteHeader />
      <CarbonPage>
        <PageHero title={c().title} lead={c().lead}>
          <div class="kh-actions">
            <Button data-kh-track="distributions_page.deploy" href="/deploy" icon={Add16}>
              {c().deploy}
            </Button>
          </div>
        </PageHero>
        <PageSection>
          <div class="kh-card-grid">
            <For each={installable(distributions)}>{(distribution) => (
              <Tile class="kh-card">
                <div class="kh-card__header">
                  <h3>{distribution.name}</h3>
                  <StatusDot tone={distribution.support === "Recommended" ? "positive" : "neutral"}>
                    {say(supportLabel(distribution.support))}
                  </StatusDot>
                </div>
                <p>{say(distribution.description)}</p>
                <dl class="kh-card__facts">
                  <div>
                    <dt>{c().release}</dt>
                    <dd>{distribution.release}</dd>
                  </div>
                  <div>
                    <dt>{c().variant}</dt>
                    <dd>{distribution.variant}</dd>
                  </div>
                  <div>
                    <dt>{c().alias}</dt>
                    <dd>
                      <code>{distribution.alias}</code>
                    </dd>
                  </div>
                  <div>
                    <dt>{c().source}</dt>
                    <dd>{distribution.source}</dd>
                  </div>
                </dl>
                <h4>{c().useCases}</h4>
                <ul>
                  <For each={distribution.useCases}>{(useCase) => (
                    <li>{say(useCase)}</li>
                  )}</For>
                </ul>
              </Tile>
            )}</For>
          </div>
        </PageSection>
      </CarbonPage>
      <SiteFooter />
    </>
  );
}
