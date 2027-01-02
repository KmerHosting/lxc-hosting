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
/** "Ubuntu 24.04 LTS" -> "Ubuntu". */
export function osFamily(name: string) {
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

/** Logo of a system, from its full name or its family. Decorative unless `label` is given: then it stands for the name. */
export function OsLogo(props: { family: string; size: number; label?: string }) {
  const logo = () => osLogo(osFamily(props.family));
  return (
    <img
      class={`kd-os-tile__logo${logo().mono ? " kd-os-tile__logo--mono" : ""}`}
      src={logo().src}
      alt={props.label ?? ""}
      title={props.label}
      width={props.size}
      height={props.size}
      style={{ width: `${props.size}px`, height: `${props.size}px` }}
    />
  );
}
