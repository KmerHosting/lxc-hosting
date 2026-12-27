import { For } from "solid-js";
import { Button, Table, TableBody, TableCell, TableHead, TableHeader, TableRow, Tile } from "@/components/ui/carbon";
import { SiteHeader, SiteFooter } from "@/components/site/SiteChrome";
import { CarbonPage, PageHero, PageSection } from "@/components/site/Page";
import { publicSeo } from "@/lib/seo";
import { locale } from "@/locale";
import { currentPublicCopy } from "@/lxc-public-i18n";
import ChevronRight16 from "@carbon/icons/es/chevron--right/16";
import { setHead } from "@/lib/head";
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

// Table words in Chinese: [Simplified, Traditional]. The other languages show the English table.
const chinese: Record<string, [string, string]> = {
  "Custom kernel": ["自定义内核", "自訂核心"],
  "Root access": ["Root 访问", "Root 存取"],
  "Windows / non-Linux OS": ["Windows / 非 Linux 系统", "Windows / 非 Linux 系統"],
  "Nested virtualization": ["嵌套虚拟化", "巢狀虛擬化"],
  "Resource efficiency": ["资源效率", "資源效率"],
  "Startup speed": ["启动速度", "啟動速度"],
  "Memory overhead": ["内存开销", "記憶體開銷"],
  "Storage overhead": ["存储开销", "儲存空間開銷"],
  Price: ["价格", "價格"],
  "Full hardware virtualization": ["完整硬件虚拟化", "完整硬體虛擬化"],
  Yes: ["是", "是"],
  No: ["否", "否"],
  Higher: ["更高", "更高"],
  Lower: ["更低", "更低"],
  Slower: ["更慢", "更慢"],
  "Very low": ["极低", "極低"],
  "Faster (seconds)": ["更快（数秒）", "更快（數秒）"],
};
const word = (text: string) => (locale().startsWith("zh") ? chinese[text]?.[locale() === "zh-Hant" ? 1 : 0] : undefined) ?? text;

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
                  <TableCell>{word(f)}</TableCell>
                  <TableCell>{word(l)}</TableCell>
                  <TableCell>{word(k)}</TableCell>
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
            <Button href="/pricing" icon={ChevronRight16}>
              {c().plans}
            </Button>
          </div>
        </PageSection>
      </CarbonPage>
      <SiteFooter />
    </>
  );
}
