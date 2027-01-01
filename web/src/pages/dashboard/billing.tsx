import { say } from "@/portal-text";
import { dash } from "@/lib/app-urls";
import { Show, createMemo, createSignal } from "solid-js";
import { Accordion, Button, InlineNotification, Search, Select } from "@/components/ui/carbon";
import { Icon } from "@/components/ui/icon";
import { DocumentStatusTag, DownloadButton, FeedbackToasts, Kpi, PageHeader, Panel, SimpleTable, money, signedMoney } from "@/components/dashboard/ui";
import { currentDashboardUiCopy } from "@/lxc-dashboard-ui-i18n";
import { currentMiscCopy } from "@/lxc-misc-i18n";
import { currentBillingCopy } from "@/lxc-billing-i18n";
import { setHead } from "@/lib/head";
import Download16 from "@carbon/icons/es/download/16";
import Launch16 from "@carbon/icons/es/launch/16";
import Wallet20 from "@carbon/icons/es/wallet/20";
import { portalFetch } from "@/lib/portal-fetch";

const CENTRAL_CREDIT_URL = dash("/?view=credit");
const ZIP_MAX = 100;

/** One entry per order: its invoice and its receipt go together. */
export function groupDocuments(documents: any[]): any[][] {
  const open = new Map<string, any[]>();
  const groups: any[][] = [];
  for (const doc of documents) {
    const key = [doc.issuedAt, doc.amount, doc.description].join("|");
    const group = open.get(key);
    if (group && [group[0].kind, doc.kind].sort().join() === "invoice,receipt") {
      group.push(doc);
      group.sort((left, right) => left.kind.localeCompare(right.kind));
      open.delete(key);
    } else {
      const entry = [doc];
      open.set(key, entry);
      groups.push(entry);
    }
  }
  return groups;
}

function csvCell(value: string) {
  return /[",\n;]/.test(value) ? `"${value.replaceAll('"', '""')}"` : value;
}

function saveBlob(blob: Blob, filename: string) {
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement("a");
  anchor.href = url;
  anchor.download = filename;
  anchor.click();
  window.setTimeout(() => URL.revokeObjectURL(url), 1_000);
}

export default function Billing() {
  setHead(() => ({
    meta: [
      { title: `${say("Billing")} — VPS Hosting (LXC)` },
      { name: "robots", content: "noindex" },
    ],
  }));
  const copy = () => currentBillingCopy();
  const ui = () => currentDashboardUiCopy();
  const t = () => currentMiscCopy();
  const [balance, setBalance] = createSignal(0);
  const [ledger, setLedger] = createSignal<any[]>([]);
  const [documents, setDocuments] = createSignal<any[]>([]);
  const [error, setError] = createSignal<string | null>(null);
  // Same filters and exports as the customer Dashboard's Invoices and receipts.
  const [query, setQuery] = createSignal("");
  const [kind, setKind] = createSignal("");
  const [year, setYear] = createSignal("");
  const [zipProgress, setZipProgress] = createSignal<{ done: number; total: number } | null>(null);
  const years = createMemo(() =>
    Array.from(new Set(documents().map((doc) => String(new Date(doc.issuedAt).getFullYear()))))
      .sort()
      .reverse(),
  );
  const kinds = createMemo(() => Array.from(new Set(documents().map((doc) => String(doc.kind)))));
  const shown = createMemo(() => {
    const needle = query().trim().toLowerCase();
    return documents().filter((doc) => {
      if (kind() && doc.kind !== kind()) return false;
      if (year() && String(new Date(doc.issuedAt).getFullYear()) !== year()) return false;
      return !needle || `${doc.number} ${doc.description}`.toLowerCase().includes(needle);
    });
  });
  const groups = createMemo(() => groupDocuments(shown()));
  const purchases = () => groups().reduce((sum, [doc]) => (doc.kind === "credit_note" ? sum : sum + Number(doc.amount || 0)), 0);
  const suffix = () => [year(), kind()].filter(Boolean).join("-") || "all";

  const exportCsv = () => {
    const header = ["Number", "Type", "Description", "Status", "Amount (USD)", "Issued"];
    const rows = shown().map((doc) => [doc.number, doc.kind, doc.description, doc.status, Number(doc.amount || 0).toFixed(2), new Date(doc.issuedAt).toISOString().slice(0, 10)]);
    const csv = "﻿" + [header, ...rows].map((row) => row.map((cell) => csvCell(String(cell ?? ""))).join(",")).join("\r\n");
    saveBlob(new Blob([csv], { type: "text/csv;charset=utf-8" }), `kmerhosting-lxc-billing-${suffix()}.csv`);
  };

  const downloadZip = async () => {
    const batch = shown().slice(0, ZIP_MAX);
    if (!batch.length) return;
    setZipProgress({ done: 0, total: batch.length });
    try {
      const { buildZip } = await import("@/lib/zip");
      const entries = [];
      for (const [index, doc] of batch.entries()) {
        const response = await portalFetch(`/api/billing/documents/${doc.id}/download`);
        if (!response.ok) throw new Error(`${doc.number}: HTTP ${response.status}`);
        entries.push({ name: `${doc.number}.pdf`, data: new Uint8Array(await response.arrayBuffer()), date: new Date(doc.issuedAt) });
        setZipProgress({ done: index + 1, total: batch.length });
      }
      saveBlob(buildZip(entries), `kmerhosting-lxc-billing-${suffix()}.zip`);
      if (shown().length > ZIP_MAX) setError(ui().billingZipLimited.replace("{count}", String(ZIP_MAX)));
    } catch (cause) {
      setError(`${ui().billingZipFailed}${cause instanceof Error ? `: ${cause.message}` : ""}`);
    } finally {
      setZipProgress(null);
    }
  };
  const kindItems = () => [{ value: "", text: ui().billingAllTypes }, ...kinds().map((id) => ({ value: id, text: id.replace("_", " ") }))];
  const yearItems = () => [{ value: "", text: ui().billingAllYears }, ...years().map((id) => ({ value: id, text: id }))];

  portalFetch("/api/billing")
    .then(async (response) => {
      if (response.status === 401) {
        window.location.href = "/login";
        return null;
      }
      if (!response.ok) throw new Error(say("Unable to load billing"));
      return response.json();
    })
    .then((payload) => {
      if (!payload) return;
      setBalance(payload.balance || 0);
      setLedger(payload.ledger || []);
      setDocuments(payload.documents || []);
    })
    .catch((err) => setError(err instanceof Error ? err.message : say("Unable to load billing")));

  const filtered = () => documents().length > 0 && shown().length === 0;

  return (
    <>
      <PageHeader title={copy().title} lead={t().billingLead} />

      <FeedbackToasts error={error()} onClearError={() => setError(null)} />

      <div class="kd-split kd-split--stretch">
        <Kpi icon={<Icon icon={Wallet20} size={20} />} label={copy().balance} value={money(balance())} meta={say("Shared KmerHosting account credit")} />
        <Panel title={copy().addCredit}>
          <p class="kd-muted-body">
            {say("Add credit from the KmerHosting dashboard. The same credit pays for your servers and their renewals.")}
          </p>
          <div>
            <Button data-kh-track="billing.add_credit" size="md" href={CENTRAL_CREDIT_URL} icon={Launch16}>
              {copy().addCredit}
            </Button>
          </div>
        </Panel>
      </div>

      <Panel title={copy().ledger}>
        <SimpleTable
          label={copy().ledger}
          columns={[
            { key: "date", header: copy().date },
            { key: "type", header: copy().type },
            { key: "description", header: copy().description },
            { key: "amount", header: copy().amount, align: "end" },
            { key: "balance", header: ui().balance, align: "end" },
          ]}
          rows={ledger().map((tx) => ({
            id: String(tx.id),
            cells: {
              date: new Date(tx.createdAt).toLocaleString(),
              type: tx.type,
              description: tx.description,
              amount: <span class={Number(tx.amount) >= 0 ? "kd-positive" : undefined}>{signedMoney(tx.amount)}</span>,
              balance: money(tx.balanceAfter),
            },
          }))}
          empty={copy().noActivity}
        />
      </Panel>

      <Panel
        title={copy().invoices}
        aside={
          documents().length ? (
            <div class="kd-panel__actions">
              <Button data-kh-track="billing.billing_export_csv" kind="ghost" size="sm" icon={Download16} disabled={!shown().length} onClick={exportCsv}>
                {ui().billingExportCsv}
              </Button>
              <Button data-kh-track="billing.billing_download_zip" kind="ghost" size="sm" icon={Download16} disabled={!shown().length || Boolean(zipProgress())} onClick={() => void downloadZip()}>
                {zipProgress()
                  ? ui()
                      .billingZipProgress.replace("{done}", String(zipProgress()!.done))
                      .replace("{total}", String(zipProgress()!.total))
                  : ui().billingDownloadZip}
              </Button>
            </div>
          ) : undefined
        }
      >
        <Show when={documents().length}>
          <div class="kd-list-filters">
            <Select data-kh-track="billing.type" id="lxc-billing-kind" size="sm" label={copy().type} hideLabel value={kind()} onChange={setKind} options={kindItems()} />
            <Select data-kh-track="billing.date" id="lxc-billing-year" size="sm" label={copy().date} hideLabel value={year()} onChange={setYear} options={yearItems()} />
            <Search size="sm" label={ui().billingSearch} placeholder={ui().billingSearch} value={query()} onValue={setQuery} />
          </div>
        </Show>
        <Show
          when={!filtered()}
          fallback={<InlineNotification kind="info" lowContrast hideCloseButton title={ui().billingNoMatch} />}
        >
          <SimpleTable
            label={copy().invoices}
            columns={[
              { key: "number", header: ui().number },
              { key: "type", header: copy().type },
              { key: "date", header: copy().date },
              { key: "description", header: copy().description },
              { key: "amount", header: copy().amount, align: "end" },
              { key: "status", header: copy().status },
              { key: "download", header: <span class="cds--visually-hidden">{say("Download")}</span>, align: "end" },
            ]}
            rows={groups().map((group) => ({ group, doc: group[0] })).map(({ group, doc }) => ({
              id: doc.id,
              cells: {
                number: <code>{doc.number}</code>,
                type: group.length > 1 ? say("Invoice and receipt") : doc.kind,
                date: new Date(doc.issuedAt).toLocaleDateString(),
                description: doc.description,
                amount: money(doc.amount),
                status: <DocumentStatusTag status={doc.status} />,
                download: <>{group.map((item) => <DownloadButton data-kh-track="billing.download_pdf" href={`/api/billing/documents/${item.id}/download`} label={`Download ${item.kind} PDF`} />)}</>,
              },
            }))}
            empty={copy().noDocuments}
          />
        </Show>
        <Show when={shown().length && documents().length}>
          <p class="kd-list-total">
            {say("Purchases and renewals: {{amount}}", { amount: money(purchases()) })}
          </p>
          <p class="kd-muted-body">{say("A top-up adds money to your balance, and your purchases then use it. It is the same money, not a second payment.")}</p>
        </Show>
      </Panel>

      <Panel title={copy().faq}>
        <Accordion data-kh-track="billing.faq"
          items={[
            { title: t().faqBillingQ, content: t().faqBillingA },
            { title: t().faqCreditQ, content: t().faqCreditA },
            { title: t().faqDocsQ, content: t().faqDocsA },
          ]}
        />
      </Panel>
    </>
  );
}
