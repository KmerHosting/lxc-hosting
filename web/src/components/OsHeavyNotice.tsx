import { Show } from "solid-js";
import { InlineNotification } from "@/components/ui/carbon";
import { isHeavyForRam, osMinRamMb } from "@/data/plans";
import { currentHostsCopy, fillHosts } from "@/lxc-hosts-i18n";

const gb = (mb: number) => (mb >= 1024 ? `${Number((mb / 1024).toFixed(2))} GB` : `${mb} MB`);

/** Warns when the chosen system is heavy for the plan's RAM. It never blocks the order. */
export function OsHeavyNotice(props: { distro: string; ramMb: number }) {
  return (
    <Show when={isHeavyForRam(props.distro, props.ramMb)}>
      <InlineNotification
        kind="warning"
        lowContrast
        hideCloseButton
        title={currentHostsCopy().heavyOsTitle}
        subtitle={fillHosts(currentHostsCopy().heavyOsText, { os: props.distro, need: gb(osMinRamMb(props.distro)), have: gb(props.ramMb) })}
      />
    </Show>
  );
}
