import { For } from "solid-js";
import { Button, Table, TableBody, TableCell, TableHead, TableHeader, TableRow, Tile } from "@/components/ui/carbon";
import { SiteHeader, SiteFooter } from "@/components/site/SiteChrome";
import { CarbonPage, PageHero, PageSection } from "@/components/site/Page";
import { publicSeo } from "@/lib/seo";
import { locale } from "@/locale";
import { currentPublicCopy } from "@/lxc-public-i18n";
import ChevronRight16 from "@carbon/icons/es/chevron--right/16";
import { say } from "@/portal-text";
import { setHead } from "@/lib/head";
/** Feature, LXC, KVM. Each text goes through say(). */
const rows: [string, string, string][] = [
  ["Custom kernel", "No", "Yes"],
  ["Root access", "Yes", "Yes"],
  ["Windows / non-Linux OS", "No", "Yes"],
  ["Nested virtualization", "No", "Yes"],
  ["Resource efficiency", "Higher", "Lower"],
  ["Startup speed", "Faster (seconds)", "Slower"],
  ["Memory overhead", "Very low", "Higher"],
  ["Storage overhead", "Very low", "Higher"],
  ["Price", "Lower", "Higher"],
  ["Full hardware virtualization", "No", "Yes"],
];

export default function LxcVsKvm() {
  setHead(() => publicSeo({
      title: locale() === "en" ? "LXC vs KVM — KmerHosting" : `${currentPublicCopy().copy.comparison.title} — KmerHosting`,
      description: locale() === "en" ? "A transparent comparison of LXC Linux containers and KVM virtual machines, so you can pick the right one." : currentPublicCopy().copy.comparison.lead,
      path: "/lxc-vs-kvm",
    }));
  const copy = () => currentPublicCopy().copy;
  const c = () => copy().comparison;
  return (
    <>
      <SiteHeader />
      <CarbonPage>
        <PageHero title={c().title} lead={c().lead} />
        <PageSection>
          <Table class="kh-table" aria-label={c().title} size="lg" useZebraStyles={false}>
            <TableHead>
              <TableRow>
                <TableHeader scope="col">{c().feature}</TableHeader>
                <TableHeader scope="col">{c().offer}</TableHeader>
                <TableHeader scope="col">KVM</TableHeader>
              </TableRow>
            </TableHead>
            <TableBody>
              {rows.map(([f, l, k]) => (
                <TableRow>
                  <TableCell>{say(f)}</TableCell>
                  <TableCell>{say(l)}</TableCell>
                  <TableCell>{say(k)}</TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        </PageSection>
        <PageSection layer>
          <div class="kh-card-grid">
            <Tile class="kh-card">
              <h3>{c().chooseLxc}</h3>
              <ul class="kh-card__list">
                <For each={c().lxcItems}>{(item) => (
                  <li>{item}</li>
                )}</For>
              </ul>
            </Tile>
            <Tile class="kh-card">
              <h3>{c().chooseKvm}</h3>
              <ul class="kh-card__list">
                <For each={c().kvmItems}>{(item) => (
                  <li>{item}</li>
                )}</For>
              </ul>
            </Tile>
          </div>
          <div class="kh-actions">
            <Button data-kh-track="lxc_vs_kvm.plans" href="/pricing" icon={ChevronRight16}>
              {c().plans}
            </Button>
          </div>
        </PageSection>
      </CarbonPage>
      <SiteFooter />
    </>
  );
}
