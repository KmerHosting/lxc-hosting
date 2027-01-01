import { Show, createEffect, createSignal } from "solid-js";
import { InlineNotification, TileGroup } from "@/components/ui/carbon";
import { StatusDot } from "@/components/dashboard/ui";
import { HostTilesSkeleton } from "@/components/FreeVpsSkeleton";
import { currentHostsCopy, fillHosts } from "@/lxc-hosts-i18n";
import { placeLabel } from "@/lib/region";
import { CountryFlag } from "@/components/CountryFlag";
import { hostFits, pickHost, useHosts } from "@/lib/hosts";

/** "Server location" step: one card per host from GET /api/hosts. The default host is pre-selected;
 * it only changes on its own when the chosen host does not fit the plan, and the reason is shown.
 * The order, the default and the badges come from the hosts' settings in the admin console. */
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
        <TileGroup data-kh-track="server_location.choose"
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
                  <Show when={placeLabel(host.countryCode, host.continentCode, " · ")}>{(place) => (
                    <span class="kd-muted kd-host-tile__place">
                      <CountryFlag country={host.countryCode} />
                      {place()}
                    </span>
                  )}</Show>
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
