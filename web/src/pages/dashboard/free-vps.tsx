import { For, Show, createSignal } from "solid-js";
import { useNavigate } from "@solidjs/router";
import { Button, Checkbox, InlineNotification, Select, TextArea, TextInput } from "@/components/ui/carbon";
import { PageHeader, Panel } from "@/components/dashboard/ui";
import { distributions, FREE_VPS } from "@/data/plans";
import ChevronRight16 from "@carbon/icons/es/chevron--right/16";
import Gift16 from "@carbon/icons/es/gift/16";

// Free VPS: one small server per account, free while the customer renews it each month.
// The order goes through POST /api/orders with plan "free" (nothing to pay, no billing details).
type InstanceRow = { id: string; hostname: string; planCode: string; status: string };

function shortName() {
  return `free-${crypto.randomUUID().replace(/-/g, "").slice(0, 6)}`;
}

export default function FreeVps() {
  const navigate = useNavigate();
  const idempotencyKey = crypto.randomUUID();
  const [distro, setDistro] = createSignal(distributions.find((item) => item.name === "Ubuntu 24.04 LTS")?.name || distributions[0]?.name || "");
  const [hostname, setHostname] = createSignal(shortName());
  const [sshKey, setSshKey] = createSignal("");
  const [accepted, setAccepted] = createSignal(false);
  const [existing, setExisting] = createSignal<InstanceRow | null>(null);
  const [loading, setLoading] = createSignal(true);
  const [submitting, setSubmitting] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);

  fetch("/api/instances")
    .then((response) => (response.ok ? response.json() : { instances: [] }))
    .then((payload: { instances?: InstanceRow[] }) => {
      setExisting((payload.instances || []).find((item) => item.planCode === "free") || null);
    })
    .catch(() => undefined)
    .finally(() => setLoading(false));

  const hostnameValid = () => /^[a-z0-9][a-z0-9-]{1,47}$/.test(hostname());

  async function create() {
    setSubmitting(true);
    setError(null);
    const response = await fetch("/api/orders", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        plan: "free",
        region: "DE-FRA",
        distro: distro(),
        hostname: hostname(),
        sshKey: sshKey().trim() || undefined,
        billingMonths: 1,
        managed: false,
        idempotencyKey,
      }),
    }).catch(() => null);
    const payload = response ? await response.json().catch(() => ({})) : {};
    if (response?.status === 401) {
      window.location.href = "/login";
      return;
    }
    if (!response?.ok) {
      setError(payload.error || "The Free VPS could not be created. Try again in a moment.");
      setSubmitting(false);
      return;
    }
    window.location.href = payload.redirectUrl || "/dashboard/instances";
  }

  return (
    <>
      <PageHeader
        title="Free VPS"
        lead="A small Linux server to learn, test and run small projects. Free while you use it: renew it for free once a month from this dashboard."
      />
      <div class="kd-split kd-free-vps">
        <div class="kd-stack">
          <Show when={existing()}>
            {(current) => (
              <InlineNotification
                kind="info"
                lowContrast
                hideCloseButton
                title="You already have a Free VPS"
                subtitle={`${current().hostname} is your free server. One Free VPS per account at a time.`}
              />
            )}
          </Show>
          <Show when={!existing() && FREE_VPS.outOfStock}>
            <InlineNotification
              kind="warning"
              lowContrast
              hideCloseButton
              title="Out of stock"
              subtitle="All Free VPS places are taken right now. Check back later, or pick a paid plan from $1/month."
            />
          </Show>
          <Show
            when={existing()}
            fallback={
              <Panel title="Your server">
                <div class="kd-stack">
                  <Select
                    id="free-distro"
                    label="Operating system"
                    value={distro()}
                    onChange={setDistro}
                    options={distributions.map((item) => ({ value: item.name, text: item.name }))}
                  />
                  <TextInput
                    id="free-hostname"
                    label="Server name"
                    value={hostname()}
                    onValue={(value) => setHostname(value.toLowerCase())}
                    invalid={!hostnameValid()}
                    invalidText="Lowercase letters, digits and hyphens, 2 to 48 characters."
                  />
                  <TextArea
                    id="free-ssh"
                    label="SSH public key (optional)"
                    helper="Without a key, a root password is shown on the server page once it is ready."
                    rows={3}
                    value={sshKey()}
                    onValue={setSshKey}
                  />
                  <Checkbox
                    id="free-rules"
                    label="I will not use this server for mining, spam, attacks, phishing or anything illegal. Abuse ends the server without notice."
                    checked={accepted()}
                    onChange={setAccepted}
                  />
                  <Show when={error()}>{(text) => <InlineNotification kind="error" lowContrast hideCloseButton title={text()} />}</Show>
                  <div>
                    <Button icon={Gift16} disabled={FREE_VPS.outOfStock || loading() || submitting() || !accepted() || !hostnameValid() || !distro()} onClick={() => void create()}>
                      {FREE_VPS.outOfStock ? "Out of stock" : submitting() ? "Creating your Free VPS..." : "Create my Free VPS"}
                    </Button>
                  </div>
                </div>
              </Panel>
            }
          >
            {(current) => (
              <div>
                <Button
                  href={`/dashboard/instances/${current().id}`}
                  onClick={(event) => {
                    if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey || event.button !== 0) return;
                    event.preventDefault();
                    navigate(`/dashboard/instances/${encodeURIComponent(String(current().id))}`);
                  }}
                  icon={ChevronRight16}
                >
                  Open {current().hostname}
                </Button>
              </div>
            )}
          </Show>
        </div>
        <aside class="kd-stack">
          <Panel title="What you get">
            <ul class="kd-free-vps__list">
              <For each={[FREE_VPS.vcpu, FREE_VPS.ram, FREE_VPS.ssd, FREE_VPS.traffic, FREE_VPS.port, "LXC virtualization, root access", FREE_VPS.snapshots]}>
                {(line) => <li>{line}</li>}
              </For>
            </ul>
          </Panel>
          <Panel title="How it stays free">
            <ul class="kd-free-vps__list">
              <li>$0, no credit or card needed.</li>
              <li>In the last {FREE_VPS.renewWindowDays} days of each month, click "Renew for free" on the server page. We send a reminder 3 days before.</li>
              <li>Not renewed: the server stops, and is deleted with its data {FREE_VPS.keepStoppedDays} days later unless you renew it.</li>
              <li>One Free VPS per account. Need more? Any paid plan starts at $1/month.</li>
            </ul>
          </Panel>
        </aside>
      </div>
    </>
  );
}
