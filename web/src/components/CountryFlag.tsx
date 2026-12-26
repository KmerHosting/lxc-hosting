import { Show } from "solid-js";
import { Icon } from "@/components/ui/icon";
import { flagUrl } from "@/lib/region";
import Earth16 from "@carbon/icons/es/earth/16";

/** Small flag before a country name, or a globe when there is no flag file. Decorative: the name stays as text. */
export function CountryFlag(props: { country?: string | null }) {
  return (
    <Show when={flagUrl(props.country)} fallback={<Icon icon={Earth16} class="kd-flag-none" />}>
      {(url) => <img class="kd-flag" src={url()} alt="" width="18" height="12" />}
    </Show>
  );
}
