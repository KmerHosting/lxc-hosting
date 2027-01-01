import { For, Show, children, type JSX } from "solid-js";
import { useNavigate } from "@solidjs/router";
import { Button } from "@/components/ui/carbon";
import { Icon } from "@/components/ui/icon";
import { Panel } from "@/components/dashboard/ui";
import { FREE_VPS, plans } from "@/data/plans";
import { currentHomeCopy } from "@/lxc-home-i18n";
import { currentHostsCopy } from "@/lxc-hosts-i18n";
import { currentMiscCopy } from "@/lxc-misc-i18n";
import { currentExtraPortsLabel } from "@/extra-ports-i18n";
import { hostFits, useHosts } from "@/lib/hosts";
import { may } from "@/lib/member-access";
import { say } from "@/portal-text";
import Checkmark16 from "@carbon/icons/es/checkmark/16";
import ChevronRight16 from "@carbon/icons/es/chevron--right/16";
import Subtract16 from "@carbon/icons/es/subtract/16";

/** One plan: name, price, one sentence, what it holds, then its action at the bottom of the card. */
function PlanCard(props: { name: string; price: number; lead: string; items: string[]; missing?: string; children?: JSX.Element }) {
  // Read once: each read of props.children would build the waitlist, and its requests, again.
  const action = children(() => props.children);
  const line = (icon: typeof Checkmark16, text: string, off = false) => (
    <li class={off ? "kd-plan-card__off" : undefined}>
      <Icon icon={icon} />
      <bdi>{text}</bdi>
    </li>
  );
  return (
    <Panel class="kd-plan-card" title={props.name} description={props.lead}>
      <p class="kd-plan-card__price">
        ${Number.isInteger(props.price) ? props.price : props.price.toFixed(2)}
        <span>{currentHomeCopy().perMonthShort}</span>
      </p>
      <ul class="kd-plan-card__list">
        <For each={props.items}>{(text) => line(Checkmark16, text)}</For>
        <Show when={props.missing}>{(text) => line(Subtract16, text(), true)}</Show>
      </ul>
      <Show when={action()}>
        <div class="kd-plan-card__action">{action()}</div>
      </Show>
    </Panel>
  );
}

/** Free VPS page: the Free plan beside the cheapest paid one. The paid card shows only to somebody
 * who may order, while a server has room; its button opens the order on the system step. */
export function FreeVpsPlans(props: { children?: JSX.Element; quiet?: boolean }) {
  const navigate = useNavigate();
  const misc = () => currentMiscCopy();
  const paid = plans.reduce((low, item) => (item.price < low.price ? item : low));
  const hosts = useHosts();
  const canOrder = () => may("billing.spend") && Boolean(hosts()?.some((host) => hostFits(host, paid.code)));
  const link = `/deploy?plan=${paid.code}&step=system`;
  return (
    <div class="kd-plan-cards">
      <PlanCard
        name={FREE_VPS.name}
        price={0}
        lead={misc().freeVpsLead}
        items={[FREE_VPS.vcpu, FREE_VPS.ram, misc().freeVpsDisk, misc().freeVpsTraffic, misc().freeVpsVirt, misc().freeVpsPort]}
        missing={misc().freeVpsNoSnapshots}
      >
        {props.children}
      </PlanCard>
      <Show when={canOrder()}>
        <PlanCard
          name={paid.name}
          price={paid.price}
          lead={currentHostsCopy().paidLead}
          items={[
            `${paid.vcpu} vCPU`,
            `${paid.ram} RAM`,
            say("{{size}} GB NVMe storage", { size: parseInt(paid.ssd, 10) }),
            say("{{size}} TB traffic per month", { size: parseInt(paid.traffic, 10) }),
            misc().freeVpsVirt,
            currentExtraPortsLabel()(paid.ports),
            `${paid.snapshots} snapshot${paid.snapshots > 1 ? "s" : ""}`,
          ]}
        >
          <Button data-kh-track="free_vps_plans.paid_action"
            kind={props.quiet ? "tertiary" : "primary"}
            icon={ChevronRight16}
            href={link}
            onClick={(event) => {
              if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey || event.button !== 0) return;
              event.preventDefault();
              navigate(link);
            }}
          >
            {currentHostsCopy().paidAction}
          </Button>
        </PlanCard>
      </Show>
    </div>
  );
}
