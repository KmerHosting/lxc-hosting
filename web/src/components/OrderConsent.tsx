import { For } from "solid-js";
import { Checkbox } from "@/components/ui/carbon";
import { currentOrderCopy } from "@/lxc-order-i18n";

/** Required checkbox of every paid order: the order button stays off until it is ticked. */
export function OrderConsent(props: { id: string; checked: boolean; onChange: (checked: boolean) => void }) {
  const copy = () => currentOrderCopy();
  // The policy names are links placed where each language needs them.
  const parts = () => copy().agreeTerms.split(/(\{\{terms\}\}|\{\{refund\}\})/);
  // The name is read inside the link, so it follows the translation file when it arrives.
  const link = (href: string, name: "termsOfService" | "refundPolicy") => (
    <a data-kh-track="order_consent.terms_link" class="cds--link cds--link--inline" href={href} target="_blank" rel="noopener noreferrer">
      {copy()[name]}
    </a>
  );
  return (
    <Checkbox data-kh-track="order_consent.accept"
      id={props.id}
      checked={props.checked}
      onChange={props.onChange}
      label={
        <For each={parts()}>
          {(part) =>
            part === "{{terms}}"
              ? link("https://kmerhosting.com/terms", "termsOfService")
              : part === "{{refund}}"
                ? link("https://kmerhosting.com/refund", "refundPolicy")
                : part
          }
        </For>
      }
    />
  );
}
