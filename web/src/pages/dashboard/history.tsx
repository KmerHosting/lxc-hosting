import { Show, createEffect, createSignal, on, onCleanup } from "solid-js";
import { A } from "@solidjs/router";
import { Button, ContentSwitcher } from "@/components/ui/carbon";
import { Icon } from "@/components/ui/icon";
import { FeedbackToasts, PageHeader, Panel, SimpleTable, StatusDot, TableSkeleton } from "@/components/dashboard/ui";
import { currentLxcCopy } from "@/i18n";
import RecentlyViewed24 from "@carbon/icons/es/recently-viewed/24";
import { portalFetch } from "@/lib/portal-fetch";

type Address = {
  fullName?: string;
  addressLine1?: string;
  addressLine2?: string;
  city?: string;
  postalCode?: string;
  country?: string;
} | null;

type HistoryItem = {
  id: string;
  category: "server" | "order" | "billing";
  kind: "event" | "order" | "billing_address";
  createdAt: string;
  level: string;
  message: string | null;
  instanceId: string | null;
  serverName: string | null;
  details: {
    plan?: string;
    status?: string;
    amount?: number | string;
    months?: number;
    previous?: Address;
    current?: Address;
    source?: "profile" | "checkout";
  } | null;
};

const FILTERS = ["all", "servers", "billing"] as const;
type Filter = (typeof FILTERS)[number];
const PAGE = 25;

function formatAddress(address: Address, empty: string) {
  if (!address) return empty;
  const locality = [address.postalCode, address.city].filter(Boolean).join(" ");
  return [address.fullName, address.addressLine1, address.addressLine2, locality, address.country].filter(Boolean).join(", ");
}

export default function HistoryPage() {
  const copy = () => currentLxcCopy();
  const [filter, setFilter] = createSignal<Filter>("all");
  const [items, setItems] = createSignal<HistoryItem[]>([]);
  const [total, setTotal] = createSignal(0);
  const [loading, setLoading] = createSignal(true);
  const [loadingMore, setLoadingMore] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);

  const load = async (offset: number) => {
    const response = await portalFetch(`/api/history?filter=${filter()}&limit=${PAGE}&offset=${offset}`);
    if (response.status === 401) {
      window.location.href = "/login";
      return null;
    }
    if (!response.ok) throw new Error(copy().historyLoadFailed);
    return (await response.json()) as { items: HistoryItem[]; total: number };
  };

  createEffect(
    on(filter, () => {
      let active = true;
      setLoading(true);
      load(0)
        .then((data) => {
          if (active && data) {
            setItems(data.items);
            setTotal(data.total);
          }
        })
        .catch((err) => active && setError(err instanceof Error ? err.message : copy().historyLoadFailed))
        .finally(() => active && setLoading(false));
      onCleanup(() => {
        active = false;
      });
    }),
  );

  const more = async () => {
    setLoadingMore(true);
    try {
      const data = await load(items().length);
      if (data) {
        setItems((current) => [...current, ...data.items]);
        setTotal(data.total);
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : copy().historyLoadFailed);
    } finally {
      setLoadingMore(false);
    }
  };

  const levelTag = (level: string) =>
    level === "error" ? (
      <StatusDot tone="negative">{copy().historyLevelError}</StatusDot>
    ) : level === "warning" ? (
      <StatusDot tone="caution">{copy().historyLevelWarning}</StatusDot>
    ) : (
      <StatusDot tone="neutral">{copy().historyLevelInfo}</StatusDot>
    );

  const describe = (item: HistoryItem) => {
    if (item.kind === "billing_address") {
      const source = item.details?.source === "checkout" ? copy().historySourceCheckout : copy().historySourceProfile;
      return (
        <div class="kd-history-change">
          <strong>{copy().historyBillingAddress}</strong>
          <span>
            {copy().historyBefore}: {formatAddress(item.details?.previous ?? null, copy().historyNoAddress)}
          </span>
          <span>
            {copy().historyAfter}: {formatAddress(item.details?.current ?? null, copy().historyNoAddress)}
          </span>
          <span class="kd-muted-body">
            {copy().historyMadeFrom}: {source}
          </span>
        </div>
      );
    }
    if (item.kind === "order") {
      const amount = Number(item.details?.amount ?? 0);
      return (
        <div class="kd-history-change">
          <strong>{copy().historyOrder}</strong>
          <span>{[item.serverName, item.details?.plan, `$${amount.toFixed(2)}`, item.details?.status].filter(Boolean).join(" · ")}</span>
        </div>
      );
    }
    return item.message;
  };

  const subject = (item: HistoryItem) => {
    if (item.instanceId) {
      return <A data-kh-track="history_page.open_server" href={`/dashboard/instances/${encodeURIComponent(item.instanceId)}`}>{item.serverName || copy().historyServer}</A>;
    }
    return item.kind === "billing_address" ? copy().historyAccount : copy().historyBilling;
  };

  return (
    <>
      <PageHeader
        title={
          <>
            <Icon icon={RecentlyViewed24} size={24} /> {copy().historyTitle}
          </>
        }
        lead={copy().historyLead}
      />
      <FeedbackToasts error={error()} onClearError={() => setError(null)} />
      <Panel aside={loading() ? null : `${items().length} / ${total()}`}>
        <div class="kd-history-filter">
          <ContentSwitcher data-kh-track="history_page.history_filter"
            size="md"
            selected={filter()}
            onChange={(name) => setFilter(name as Filter)}
            label={copy().historyFilter}
            items={[
              { name: "all", text: copy().historyAll },
              { name: "servers", text: copy().historyServers },
              { name: "billing", text: copy().historyBillingFilter },
            ]}
          />
        </div>
        <Show when={!loading()} fallback={<TableSkeleton columns={4} rows={6} />}>
          <SimpleTable
            label={copy().historyTitle}
            columns={[
              { key: "date", header: copy().historyDate },
              { key: "subject", header: copy().historySubject },
              { key: "change", header: copy().historyChange },
              { key: "level", header: copy().historyLevel },
            ]}
            rows={items().map((item) => ({
              id: item.id,
              cells: {
                date: new Date(item.createdAt).toLocaleString(),
                subject: subject(item),
                change: describe(item),
                level: levelTag(item.level),
              },
            }))}
            empty={copy().historyEmpty}
          />
        </Show>
        <Show when={!loading() && items().length < total()}>
          <div class="kd-history-more">
            <Button data-kh-track="history_page.history_load_more" kind="tertiary" size="md" onClick={() => void more()} disabled={loadingMore()}>
              {copy().historyLoadMore}
            </Button>
          </div>
        </Show>
      </Panel>
    </>
  );
}
