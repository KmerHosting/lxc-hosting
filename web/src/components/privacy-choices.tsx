import { createEffect, createSignal, For, on, onCleanup, Show } from "solid-js";
import Close16 from "@carbon/icons/es/close/16";
import { Button, CarbonLink, InlineNotification, Modal, Toggle } from "@/components/ui/carbon";
import { privacySignal, saveConsent, type ConsentCategory } from "@/lib/consent";
import { allowChat, onChatQuestion, type LiveChatHandlers } from "@/lib/live-chat";
import { cardClosed, choice, closeCard, closePreferences, openPreferences, preferencesOpen } from "@/lib/privacy";
import { say } from "@/portal-text";
import { isTeamView, WEBSITE } from "@/lib/usage";

// Every button here is left out of the statistics: a refusal is never counted.

const ALL: readonly ConsentCategory[] = ["a", "i", "c", "m"];
const CATEGORIES: ReadonlyArray<{ id: ConsentCategory; title: () => string; text: () => string }> = [
  { id: "a", title: () => say("Audience measurement"), text: () => say("We count the pages viewed, the buttons used and where visits come from. Provider: KmerHosting. A random key stays in this tab and expires after 30 minutes without activity. Daily totals are kept for 13 months. These statistics contain no IP address and no account.") },
  { id: "i", title: () => say("Interactions"), text: () => say("On public pages, your device adds up which areas are hovered over and how far the page is scrolled, then sends the totals. We never record your screen, your keystrokes or what you type in forms. Provider: KmerHosting. Daily totals are kept for 13 months.") },
  { id: "c", title: () => say("Live chat"), text: () => say("Loads the chat of our provider Brevo, which receives your IP address, details of your browser, the page you are on and the messages you write. You can open a ticket without it.") },
  { id: "m", title: () => say("Affiliation"), text: () => say("If you arrive through a partner's link, its code is kept for up to 60 days so that the partner is credited. Provider: KmerHosting.") },
];

function CookiePolicyLink() {
  return <CarbonLink data-kh-notrack inline href={`${WEBSITE}/cookies`} target="_blank" rel="noopener">{say("Cookie Policy")}</CarbonLink>;
}

/** The question of the home page, until there is an answer. It never covers the page or blocks it. */
export function PrivacyCard() {
  const [failed, setFailed] = createSignal(false);
  const [saving, setSaving] = createSignal(false);
  const save = async (categories: readonly ConsentCategory[]) => {
    setSaving(true);
    setFailed(!(await saveConsent(categories)));
    setSaving(false);
  };
  return (
    <Show when={choice().known && !choice().decided && !cardClosed() && !preferencesOpen() && !isTeamView()}>
      <section class="privacy-card" aria-labelledby="privacy-card-title" data-kh-notrack>
        <div class="privacy-card__head">
          <h2 id="privacy-card-title">{say("Your privacy choices")}</h2>
          <Button data-kh-notrack kind="ghost" size="sm" iconOnly icon={Close16} label={say("Close without accepting")} align="left" onClick={closeCard} />
        </div>
        <p>{say("We use essential cookies to run and secure KmerHosting. With your permission, we can also measure visits and interactions, enable live chat and credit the partner who sent you. You can decline all optional cookies or choose which ones to allow.")} <CookiePolicyLink /></p>
        <Show when={failed()}><p class="privacy-card__error" role="alert">{say("Your choice could not be saved. Please try again.")}</p></Show>
        <div class="privacy-card__actions">
          <Button data-kh-notrack size="sm" kind="tertiary" disabled={saving()} onClick={() => void save(ALL)}>{say("Accept all")}</Button>
          <Button data-kh-notrack size="sm" kind="tertiary" disabled={saving()} onClick={() => void save([])}>{say("Reject all")}</Button>
          <Button data-kh-notrack size="sm" kind="ghost" class="privacy-card__manage" onClick={openPreferences}>{say("Manage preferences")}</Button>
        </div>
      </section>
    </Show>
  );
}

function Preferences() {
  const [wanted, setWanted] = createSignal<readonly ConsentCategory[]>([]);
  const [failed, setFailed] = createSignal(false);
  const [saving, setSaving] = createSignal(false);
  // Only what was really accepted is on: nothing is suggested.
  createEffect(on(preferencesOpen, (open) => {
    if (!open) return;
    setFailed(false);
    setWanted(choice().categories);
  }));
  const save = async (categories: readonly ConsentCategory[]) => {
    setSaving(true);
    const saved = await saveConsent(categories);
    setSaving(false);
    setFailed(!saved);
    if (saved) closePreferences();
  };
  return (
    <Show when={preferencesOpen()}>
      <Modal data-kh-notrack passive heading={say("Your privacy choices")} size="sm" onClose={closePreferences} class="privacy-choices">
        <p>{say("Each option is separate and stays off until you turn it on. Your choice is kept in this browser for 180 days, and you can change it at any time.")} <CookiePolicyLink /></p>
        <ul class="privacy-choices__list">
          <li>
            <div class="privacy-choices__text">
              <h3>{say("Strictly necessary")}</h3>
              <p>{say("Sign-in, security, language, theme, your order and this choice. Provider: KmerHosting.")}</p>
            </div>
            <span class="privacy-choices__always">{say("Always on")}</span>
          </li>
          <For each={CATEGORIES}>
            {(category) => {
              const blocked = () => category.id === "m" && privacySignal();
              return (
                <li>
                  <div class="privacy-choices__text">
                    <h3 id={`privacy-${category.id}-title`}>{category.title()}</h3>
                    <p>{category.text()}</p>
                    <Show when={blocked()}><p>{say("Your browser sends a Global Privacy Control signal: this option stays off.")}</p></Show>
                  </div>
                  <Toggle
                    data-kh-notrack
                    id={`privacy-${category.id}`}
                    size="sm"
                    hideLabel
                    label={category.title()}
                    labelA=" "
                    labelB=" "
                    on={wanted().includes(category.id)}
                    disabled={blocked() || saving()}
                    onToggle={(on) => setWanted(on ? [...wanted(), category.id] : wanted().filter((id) => id !== category.id))}
                  />
                </li>
              );
            }}
          </For>
        </ul>
        <Show when={failed()}>
          <InlineNotification kind="error" lowContrast hideCloseButton role="alert" title={say("Your choice could not be saved. Please try again.")} />
        </Show>
        <div class="privacy-choices__footer">
        <Button data-kh-notrack kind="secondary" disabled={saving()} onClick={() => void save([])}>{say("Reject all")}</Button>
        <Button data-kh-notrack kind="secondary" disabled={saving()} onClick={() => void save(ALL)}>{say("Accept all")}</Button>
        <Button data-kh-notrack disabled={saving()} onClick={() => void save(wanted())}>{say("Save my choices")}</Button>
        </div>
      </Modal>
    </Show>
  );
}

function ChatQuestion() {
  const [handlers, setHandlers] = createSignal<LiveChatHandlers | null>(null);
  const [failed, setFailed] = createSignal(false);
  const [saving, setSaving] = createSignal(false);
  const close = () => setHandlers(null);
  onCleanup(onChatQuestion((next) => { setFailed(false); setHandlers(next); }));
  const start = async () => {
    const asked = handlers();
    if (!asked) return;
    setSaving(true);
    const started = await allowChat(choice().categories, asked);
    setSaving(false);
    setFailed(!started);
    if (started) close();
  };
  const ticket = () => {
    const open = handlers()?.onTicket;
    close();
    if (open) open();
    else window.location.assign(`${WEBSITE}/support`);
  };
  return (
    <Show when={handlers()}>
      <Modal data-kh-notrack passive heading={say("Start the live chat?")} size="xs" onClose={close}>
        <p>{say("The chat is provided by Brevo. Starting it allows this service only: your other choices do not change.")}</p>
        <Show when={failed()}><p class="privacy-card__error" role="alert">{say("Your choice could not be saved. Please try again.")}</p></Show>
        <div class="privacy-choices__footer">
        <Button data-kh-notrack kind="secondary" onClick={ticket}>{say("Open a ticket")}</Button>
        <Button data-kh-notrack disabled={saving()} onClick={() => void start()}>{say("Start the chat")}</Button>
        </div>
      </Modal>
    </Show>
  );
}

/** The dialogs, once for the whole app. */
export function PrivacyCenter() {
  return (
    <>
      <Preferences />
      <ChatQuestion />
    </>
  );
}

/** "Manage cookies" of the sign-in screens, the order pages and the menus. */
export function ManageCookiesButton(props: { class?: string }) {
  return <button type="button" class={`manage-cookies ${props.class ?? ""}`.trim()} data-kh-notrack onClick={openPreferences}>{say("Manage cookies")}</button>;
}

/** What is allowed now, in words, for the account settings. */
export function allowedList(): string {
  const names = CATEGORIES.filter((category) => choice().categories.includes(category.id)).map((category) => category.title());
  return names.length ? say("Allowed now: {{v0}}", { v0: names.join(", ") }) : say("Everything optional is off.");
}
