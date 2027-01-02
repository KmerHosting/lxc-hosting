import { say } from "@/portal-text";
import { Show } from "solid-js";
import { Select, TileGroup } from "@/components/ui/carbon";
import { StatusDot } from "@/components/dashboard/ui";
import { OsLogo, osFamily } from "@/components/OsLogo";
import { OsHeavyNotice } from "@/components/OsHeavyNotice";
import { codename, distributions, withCodename } from "@/data/plans";
import { useInstallable } from "@/lib/hosts";
import { currentOrderCopy, stripStep } from "@/lxc-order-i18n";
import { currentProvisionCopy } from "@/lxc-provision-i18n";

/** "System" step of the paid order and of the Free VPS: family tiles, version list and details. */
export function OsPicker(props: { distro: string; onChange: (distro: string) => void; ramMb: number }) {
  const order = () => currentOrderCopy();
  const installable = useInstallable();
  const osFamilies = () => Array.from(new Set(installable(distributions).map((item) => osFamily(item.name))));
  const support = (level: string) => (level === "Recommended" ? order().popular : level === "Stable" ? order().stable : level === "Advanced" ? order().advanced : level);
  const selectedDistribution = () => distributions.find((distribution) => distribution.name === props.distro)!;
  return (
    <>
      <TileGroup data-kh-track="os_picker.filter"
        name="os-family"
        legend={stripStep(currentProvisionCopy().operatingSystem)}
        class="kd-os-grid"
        value={osFamily(props.distro)}
        onChange={(family) => {
          const versions = installable(distributions).filter((item) => osFamily(item.name) === family);
          const pick = versions.find((item) => item.support === "Recommended") ?? versions[0];
          if (pick) props.onChange(pick.name);
        }}
        options={osFamilies().map((family) => ({
          value: family,
          class: "kd-os-tile",
          content: (
            <>
              <OsLogo family={family} size={32} />
              <span>{family}</span>
            </>
          ),
        }))}
      />
      <Select data-kh-track="os_picker.version"
        id="linux-distribution"
        label={order().version}
        value={props.distro}
        onChange={props.onChange}
        options={installable(distributions)
          .filter((distribution) => osFamily(distribution.name) === osFamily(props.distro))
          .map((distribution) => ({ value: distribution.name, text: `${withCodename(distribution.name)}${codename(distribution.name) ? "" : ` · ${distribution.release}`} · ${support(distribution.support)}` }))}
      />
      <div class="kd-order-choice">
        <div class="kd-order-choice__head">
          <strong>{selectedDistribution().name}</strong>
          <Show when={codename(selectedDistribution().name)}>
            <span class="kd-muted">{"\u201c"}{codename(selectedDistribution().name)}{"\u201d"}</span>
          </Show>
          <StatusDot tone={selectedDistribution().support === "Recommended" ? "positive" : "neutral"}>
            {support(selectedDistribution().support)}
          </StatusDot>
        </div>
        <p>{say(selectedDistribution().description)}</p>
        <span class="kd-muted">
          {say("Release")}: {selectedDistribution().release}. {say("Best for")}: {selectedDistribution().useCases.map((item) => say(item)).join(", ")}
        </span>
      </div>
      <OsHeavyNotice distro={props.distro} ramMb={props.ramMb} />
    </>
  );
}
