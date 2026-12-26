import { For } from "solid-js";
import { Checkbox } from "@/components/ui/carbon";
import { currentOrderCopy } from "@/lxc-order-i18n";

/** Required checkbox of every paid order: the order button stays off until it is ticked. */
export function OrderConsent(props: { id: string; checked: boolean; onChange: (checked: boolean) => void }) {
  const copy = () => currentOrderCopy();
  // The policy names are links placed where each language needs them.
  const parts = () => copy().agreeTerms.split(/(\{\{terms\}\}|\{\{refund\}\})/);
  const link = (href: string, label: string) => (
    <a class="cds--link cds--link--inline" href={href} target="_blank" rel="noopener noreferrer">
      {label}
    </a>
  );
  return (
    <Checkbox
      id={props.id}
      checked={props.checked}
      onChange={props.onChange}
      label={
        <For each={parts()}>
          {(part) =>
            part === "{{terms}}"
              ? link("https://kmerhosting.com/terms", copy().termsOfService)
              : part === "{{refund}}"
                ? link("https://kmerhosting.com/refund", copy().refundPolicy)
                : part
          }
        </For>
      }
    />
  );
}
