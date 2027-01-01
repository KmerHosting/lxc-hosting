import { allowedList } from "@/components/privacy-choices";
import { openPreferences } from "@/lib/privacy";
import { say } from "@/portal-text";
import { currentHomeCopy } from "@/lxc-home-i18n";
import { dash } from "@/lib/app-urls";
import { Show, createSignal, type JSX } from "solid-js";
import { A } from "@solidjs/router";
import { Button, TextInput } from "@/components/ui/carbon";
import { Icon } from "@/components/ui/icon";
import { FeedbackToasts, PageHeader, Panel, PanelSkeleton } from "@/components/dashboard/ui";
import { currentLxcCopy } from "@/i18n";
import Edit16 from "@carbon/icons/es/edit/16";
import Launch16 from "@carbon/icons/es/launch/16";
import Location20 from "@carbon/icons/es/location/20";
import Password20 from "@carbon/icons/es/password/20";
import UserAvatar20 from "@carbon/icons/es/user--avatar/20";
import { portalFetch } from "@/lib/portal-fetch";

type BillingForm = {
  fullName: string;
  addressLine1: string;
  addressLine2: string;
  city: string;
  postalCode: string;
  country: string;
};
const EMPTY_FORM: BillingForm = { fullName: "", addressLine1: "", addressLine2: "", city: "", postalCode: "", country: "" };

type ProfilePayload = {
  user?: { id: string; email: string; fullName: string | null; country: string | null; createdAt: string | null };
  billingProfile?: {
    fullName?: string | null;
    addressLine1?: string | null;
    addressLine2?: string | null;
    city?: string | null;
    postalCode?: string | null;
    country?: string | null;
  } | null;
};

function Field(props: { label: string; children: JSX.Element }) {
  return (
    <div>
      <dt>{props.label}</dt>
      <dd>{props.children}</dd>
    </div>
  );
}

export default function ProfileSettings() {
  const copy = () => currentLxcCopy();
  const [payload, setPayload] = createSignal<ProfilePayload | null>(null);
  const [loading, setLoading] = createSignal(true);
  const [error, setError] = createSignal<string | null>(null);
  const [message, setMessage] = createSignal<string | null>(null);
  const [editing, setEditing] = createSignal(false);
  const [saving, setSaving] = createSignal(false);
  const [form, setForm] = createSignal<BillingForm>(EMPTY_FORM);

  portalFetch("/api/profile")
    .then(async (response) => {
      if (response.status === 401) {
        window.location.href = "/login";
        return null;
      }
      if (!response.ok) throw new Error(say("Unable to load profile"));
      return response.json() as Promise<ProfilePayload>;
    })
    .then((data) => {
      if (data) setPayload(data);
    })
    .catch((err) => setError(err instanceof Error ? err.message : say("Unable to load profile")))
    .finally(() => setLoading(false));

  const user = () => payload()?.user;
  const billing = () => payload()?.billingProfile;

  const startEditing = () => {
    setForm({
      fullName: billing()?.fullName || user()?.fullName || "",
      addressLine1: billing()?.addressLine1 || "",
      addressLine2: billing()?.addressLine2 || "",
      city: billing()?.city || "",
      postalCode: billing()?.postalCode || "",
      country: billing()?.country || user()?.country || "",
    });
    setMessage(null);
    setEditing(true);
  };

  const formValid = () => {
    const f = form();
    return f.fullName.trim().length >= 2 && f.addressLine1.trim().length >= 3 && f.city.trim().length >= 2 && f.postalCode.trim().length >= 1 && f.country.trim().length >= 2;
  };

  const saveBilling = async () => {
    setSaving(true);
    setError(null);
    try {
      const sent = form();
      const response = await portalFetch("/api/profile/billing", {
        method: "PUT",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(sent),
      });
      const result = await response.json().catch(() => ({}));
      if (!response.ok) throw new Error(result.error || copy().billingSaveFailed);
      setPayload((current) => (current ? { ...current, billingProfile: { ...sent } } : current));
      setMessage(result.changed ? copy().billingAddressSaved : copy().billingAddressUnchanged);
      setEditing(false);
    } catch (err) {
      setError(err instanceof Error ? err.message : copy().billingSaveFailed);
    } finally {
      setSaving(false);
    }
  };

  const input = (key: keyof BillingForm, label: string, wide = false, maxLength = 200) => (
    <div class={wide ? "kd-billing-form__wide" : undefined}>
      <TextInput
        id={`billing-${key}`}
        label={label}
        value={form()[key]}
        maxLength={maxLength}
        onValue={(value) => setForm((current) => ({ ...current, [key]: value }))}
        disabled={saving()}
      />
    </div>
  );

  return (
    <>
      <PageHeader
        title={currentHomeCopy().profileSettings}
        lead={copy().profileLead}
        actions={
          <Button data-kh-track="profile_settings.manage_central_account" href={dash("/?view=account")} target="_blank" rel="noreferrer" icon={Launch16}>
            {copy().manageCentralAccount}
          </Button>
        }
      />

      <Show when={loading()}>
        <div class="kd-split">
          <PanelSkeleton lines={5} />
          <PanelSkeleton lines={3} />
        </div>
        <PanelSkeleton lines={5} />
      </Show>
      <FeedbackToasts error={error()} message={message()} onClearError={() => setError(null)} onClearMessage={() => setMessage(null)} />

      <Show when={user()}>
        {(current) => (
          <div class="kd-split">
            <Panel
              title={
                <>
                  <Icon icon={UserAvatar20} size={20} /> {copy().identity}
                </>
              }
            >
              <dl class="kd-dl">
                <Field label={copy().email}>{current().email}</Field>
                <Field label={copy().fullName}>{current().fullName || "—"}</Field>
                <Field label={copy().country}>{current().country || "—"}</Field>
                <Field label={copy().accountId}>
                  <code>{current().id}</code>
                </Field>
                <Field label={copy().linkedSince}>{current().createdAt ? new Date(current().createdAt!).toLocaleDateString() : "—"}</Field>
              </dl>
            </Panel>

            <Panel
              title={
                <>
                  <Icon icon={Password20} size={20} /> {copy().accountSecurity}
                </>
              }
            >
              <p>{copy().securityLead}</p>
              <p class="kd-muted-body">{copy().securityHelp}</p>
            </Panel>
          </div>
        )}
      </Show>

      <Show when={!loading()}>
        <Panel
          title={
            <>
              <Icon icon={Location20} size={20} /> {copy().billingAddressTitle}
            </>
          }
          description={
            <>
              {copy().billingAddressHelp} <A data-kh-track="profile_settings.billing_see_history" href="/dashboard/history">{copy().billingSeeHistory}</A>
            </>
          }
          aside={
            !editing() ? (
              <Button data-kh-notrack kind="ghost" size="sm" icon={Edit16} onClick={startEditing}>
                {copy().editBillingAddress}
              </Button>
            ) : null
          }
        >
          <Show
            when={editing()}
            fallback={
              <Show when={billing()} fallback={<p class="kd-muted-body">{copy().noLegacyBilling}</p>}>
                {(saved) => (
                  <dl class="kd-dl">
                    <Field label={copy().name}>{saved().fullName || "—"}</Field>
                    <Field label={copy().address}>{[saved().addressLine1, saved().addressLine2].filter(Boolean).join(", ") || "—"}</Field>
                    <Field label={copy().city}>{saved().city || "—"}</Field>
                    <Field label={copy().postalCode}>{saved().postalCode || "—"}</Field>
                    <Field label={copy().country}>{saved().country || "—"}</Field>
                  </dl>
                )}
              </Show>
            }
          >
            <form
              onSubmit={(event) => {
                event.preventDefault();
                if (formValid()) void saveBilling();
              }}
            >
              <div class="kd-billing-form">
                {input("fullName", copy().name, true, 120)}
                {input("addressLine1", copy().address, true)}
                {input("addressLine2", copy().addressLine2Optional, true)}
                {input("city", copy().city, false, 100)}
                {input("postalCode", copy().postalCode, false, 30)}
                {input("country", copy().country, false, 80)}
              </div>
              <div class="kd-billing-actions">
                <Button data-kh-notrack type="submit" disabled={saving() || !formValid()}>
                  {copy().saveBillingAddress}
                </Button>
                <Button data-kh-notrack kind="secondary" onClick={() => setEditing(false)} disabled={saving()}>
                  {copy().cancel}
                </Button>
              </div>
            </form>
          </Show>
        </Panel>
      </Show>
      <Panel title={say("Your privacy choices")}>
        <p>{allowedList()}</p>
        <div class="kd-billing-actions">
          <Button data-kh-notrack kind="tertiary" size="md" onClick={openPreferences}>{say("Manage preferences")}</Button>
        </div>
      </Panel>
    </>
  );
}
