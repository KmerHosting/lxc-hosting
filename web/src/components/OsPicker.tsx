import { say } from "@/portal-text";
import { Show } from "solid-js";
import { Select, TileGroup } from "@/components/ui/carbon";
import { StatusDot } from "@/components/dashboard/ui";
import { OsHeavyNotice } from "@/components/OsHeavyNotice";
import { codename, distributions, withCodename } from "@/data/plans";
import { useInstallable } from "@/lib/hosts";
import { currentOrderCopy, stripStep } from "@/lxc-order-i18n";
import { currentProvisionCopy } from "@/lxc-provision-i18n";

// Families of the distribution list, in catalog order, each with its real logo when one exists.
const familyPrefixes = [
  "Ubuntu",
  "Debian",
  "Alpine",
  "Rocky Linux",
  "AlmaLinux",
  "CentOS Stream",
  "Fedora",
  "Amazon Linux",
  "Arch Linux",
  "Gentoo Linux",
  "Oracle Linux",
  "openEuler",
  "openSUSE",
  "Devuan",
  "Linux Mint",
  "ALT Linux",
  "Slackware",
  "Void Linux",
  "OpenWrt",
  "Kali Linux",
];
function osFamily(name: string) {
  return familyPrefixes.find((prefix) => name.startsWith(prefix)) ?? name;
}
const osLogoFiles: Record<string, { file: string; mono?: boolean }> = {
  Ubuntu: { file: "ubuntu" },
  Debian: { file: "debian" },
  Alpine: { file: "alpinelinux" },
  "Rocky Linux": { file: "rockylinux" },
  AlmaLinux: { file: "almalinux", mono: true },
  "CentOS Stream": { file: "centos" },
  Fedora: { file: "fedora" },
  "Amazon Linux": { file: "amazonwebservices", mono: true },
  "Arch Linux": { file: "archlinux" },
  "Gentoo Linux": { file: "gentoo" },
  "Oracle Linux": { file: "oracle" },
  openSUSE: { file: "opensuse" },
  "Linux Mint": { file: "linuxmint" },
  Slackware: { file: "slackware", mono: true },
  "Void Linux": { file: "voidlinux" },
  OpenWrt: { file: "openwrt" },
  "Kali Linux": { file: "kalilinux" },
};
function osLogo(family: string) {
  const logo = osLogoFiles[family] ?? { file: "linux", mono: true };
  return { src: `/os-logos/${logo.file}.svg`, mono: Boolean(logo.mono) };
}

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
              <img class={`kd-os-tile__logo${osLogo(family).mono ? " kd-os-tile__logo--mono" : ""}`} src={osLogo(family).src} alt="" width="32" height="32" />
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
