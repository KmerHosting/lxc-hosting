import { locale } from "@/locale";
import { For } from "solid-js";
import { Button } from "@/components/ui/carbon";
import { SiteHeader, SiteFooter } from "@/components/site/SiteChrome";
import { CarbonPage, PageHero, PageSection, Prose } from "@/components/site/Page";
import { publicSeo } from "@/lib/seo";
import { currentPublicCopy } from "@/lxc-public-i18n";
import ChevronRight16 from "@carbon/icons/es/chevron--right/16";
import { setHead } from "@/lib/head";
export default function LxcExplained() {
  setHead(() => publicSeo({
      title: locale() === "en" ? "LXC Explained — KmerHosting" : `${currentPublicCopy().copy.lxc.title} — KmerHosting`,
      description: locale() === "en" ? "What LXC is, how it differs from Docker and KVM, and when it's the right choice for your Linux server workload." : currentPublicCopy().copy.lxc.lead,
      path: "/lxc",
    }));
  const copy = () => currentPublicCopy().copy;
  const c = () => copy().lxc;
  return (
    <>
      <SiteHeader />
      <CarbonPage>
        <PageHero title={c().title} lead={c().lead} />
        <PageSection narrow>
          <Prose>
            <h2>{c().what}</h2>
            <p>{c().whatBody}</p>
            <h2>{c().docker}</h2>
            <p>{c().dockerBody}</p>
            <h2>{c().kvm}</h2>
            <p>{c().kvmBody}</p>
            <h2>{c().choose}</h2>
            <ul>
              <For each={c().chooseItems}>{(item) => (
                <li>{item}</li>
              )}</For>
            </ul>
            <h2>{c().instead}</h2>
            <ul>
              <For each={c().insteadItems}>{(item) => (
                <li>{item}</li>
              )}</For>
            </ul>
          </Prose>
          <div class="kh-actions">
            <Button data-kh-track="lxc_explained.comparison" href="/lxc-vs-kvm" kind="tertiary" icon={ChevronRight16}>
              {c().comparison}
            </Button>
          </div>
        </PageSection>
      </CarbonPage>
      <SiteFooter />
    </>
  );
}
