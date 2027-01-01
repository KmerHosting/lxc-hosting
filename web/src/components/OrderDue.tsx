import { Show, createEffect, createSignal, on } from "solid-js";
import { MIN_TOPUP_MICROS, topUpFor } from "@/lib/purchase-draft";
import { readBalance } from "@/lib/purchase";
import { currentProvisionCopy, monthsLabel } from "@/lxc-provision-i18n";
import { say } from "@/portal-text";

const usd = (micros: number) => `$${(micros / 1_000_000).toFixed(2)}`;

/** Under the amount due: the next renewal, the balance and what a top-up would leave. Signed out, only the minimum is said. */
export function OrderDue(props: { account: string | null | undefined; dueMicros: number; renewalMicros: number; months: number }) {
  const [balance, setBalance] = createSignal<number | null>(null);
  createEffect(on(() => props.account, (account) => { if (account) void readBalance().then(setBalance); else setBalance(null); }));
  const short = () => (balance() ?? 0) < props.dueMicros;
  const sums = () => topUpFor(props.dueMicros, balance() ?? 0);
  return (
    <Show when={props.dueMicros > 0}>
      <dl class="kd-order-lines">
        <div>
          <dt>{say("Renewal")}</dt>
          <dd>{usd(props.renewalMicros)} / {monthsLabel(currentProvisionCopy(), props.months)}</dd>
        </div>
        <Show when={balance() !== null}>
          <div>
            <dt>{say("Your balance")}</dt>
            <dd>{usd(balance()!)}</dd>
          </div>
          <Show when={short()}>
            <div>
              <dt>{say("Top-up needed")}</dt>
              <dd>{usd(sums().topUp)}</dd>
            </div>
          </Show>
          <div>
            <dt>{say("Balance after this order")}</dt>
            <dd>{usd(short() ? sums().left : balance()! - props.dueMicros)}</dd>
          </div>
        </Show>
      </dl>
      <Show when={props.account === null && props.dueMicros < MIN_TOPUP_MICROS}>
        <p class="kd-muted">{say("The minimum top-up is {{v0}}. The {{v1}} left over stays on your balance.", { v0: usd(MIN_TOPUP_MICROS), v1: usd(MIN_TOPUP_MICROS - props.dueMicros) })}</p>
      </Show>
    </Show>
  );
}
