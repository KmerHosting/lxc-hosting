import { Show, createEffect, createSignal } from "solid-js";
import { InlineNotification, TileGroup } from "@/components/ui/carbon";
import { StatusDot } from "@/components/dashboard/ui";
import { HostTilesSkeleton } from "@/components/FreeVpsSkeleton";
import { currentHostsCopy, fillHosts } from "@/lxc-hosts-i18n";
import { locale } from "@/locale";
import { hostFits, pickHost, useHosts } from "@/lib/hosts";

/** "Server location" step: one card per host from GET /api/hosts. The default host is pre-selected;
 * it only changes on its own when the chosen host does not fit the plan, and the reason is shown. */
// Where each host is (from its IP address): country code and continent.
const HOST_PLACES: Record<string, { country: string; continent: "continentEurope" }> = {
  host77: { country: "DE", continent: "continentEurope" },
  "kmerhosting-server-1": { country: "FR", continent: "continentEurope" },
};

function hostPlace(id: string, continent: (key: "continentEurope") => string) {
  const place = HOST_PLACES[id];
  if (!place) return null;
  let country = place.country;
  try {
    country = new Intl.DisplayNames([locale()], { type: "region" }).of(place.country) ?? place.country;
  } catch {
    // Unknown locale: keep the country code.
  }
  return `${country} · ${continent(place.continent)}`;
}

export function ServerLocation(props: { plan: string; hostId: string | undefined; onChange: (hostId: string | undefined) => void; name?: string }) {
  const hosts = useHosts();
  const copy = () => currentHostsCopy();
  const [notice, setNotice] = createSignal<string | null>(null);

  createEffect(() => {
    const list = hosts();
    if (!list || list.length === 0) {
      if (list) props.onChange(undefined);
      return;
    }
    const current = list.find((h) => h.id === props.hostId);
    if (current && hostFits(current, props.plan)) {
      setNotice(null);
      return;
    }
    const next = pickHost(list, props.plan, props.hostId);
    if (next && current && next.id !== current.id) setNotice(fillHosts(copy().hostSwitched, { from: current.name, to: next.name }));
    else if (!current) setNotice(null);
    props.onChange(next?.id);
  });

  const badge = (status: string) =>
    status === "recommended" ? (
      <StatusDot tone="positive">{copy().badgeRecommended}</StatusDot>
    ) : status === "high_demand" ? (
      <StatusDot tone="caution">{copy().badgeHighDemand}</StatusDot>
    ) : (
      <StatusDot tone="neutral">{copy().badgeMaintenance}</StatusDot>
    );

  return (
    <div class="kd-stack">
      <Show when={!hosts()}>
        <HostTilesSkeleton />
      </Show>
      <Show when={hosts() && hosts()!.length === 0}>
        <InlineNotification kind="warning" lowContrast hideCloseButton title={copy().hostsLoadError} />
      </Show>
      <Show when={hosts() && hosts()!.length > 0}>
        <p class="kd-muted">{copy().serverLocationHelp}</p>
        <Show when={notice()}>{(text) => <InlineNotification kind="info" lowContrast hideCloseButton title={text()} />}</Show>
        <Show when={!hosts()!.some((h) => hostFits(h, props.plan))}>
          <InlineNotification kind="warning" lowContrast hideCloseButton title={copy().noHostFits} />
        </Show>
        <TileGroup
          name={props.name ?? "server-location"}
          legend={copy().serverLocation}
          class="kd-host-grid"
          value={props.hostId ?? ""}
          onChange={(value) => props.onChange(value)}
          options={hosts()!.map((host) => {
            const fits = hostFits(host, props.plan);
            return {
              value: host.id,
              disabled: !fits,
              class: "kd-host-tile",
              content: (
                <>
                  <strong class="kd-host-tile__name">{host.name}</strong>
                  <Show when={hostPlace(host.id, (key) => copy()[key])}>{(place) => <span class="kd-muted">{place()}</span>}</Show>
                  {badge(host.status)}
                  <Show when={host.status !== "maintenance" && !fits}>
                    <span class="kd-muted">{copy().fullForPlan}</span>
                  </Show>
                </>
              ),
            };
          })}
        />
      </Show>
    </div>
  );
}
