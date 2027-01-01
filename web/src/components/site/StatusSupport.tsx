import { Show, createSignal, type JSX } from "solid-js";
import { Button, Modal } from "@/components/ui/carbon";
import { Icon, type IconDescriptor } from "@/components/ui/icon";
import { dashTheme } from "@/components/dashboard/theme";
import { openLiveChat } from "@/lib/live-chat";
import { STATUS_HOME_URL, STATUS_PAGE_URL, STATUS_SUPPORT_EMAIL, STATUS_WHATSAPP_NUMBER, STATUS_WHATSAPP_URL, statusSupportCopy } from "@/lib/status-support";
import Asleep20 from "@carbon/icons/es/asleep/20";
import Chat20 from "@carbon/icons/es/chat/20";
import ChevronRight16 from "@carbon/icons/es/chevron--right/16";
import Email20 from "@carbon/icons/es/email/20";
import Headset16 from "@carbon/icons/es/headset/16";
import Home20 from "@carbon/icons/es/home/20";
import Launch16 from "@carbon/icons/es/launch/16";
import Light20 from "@carbon/icons/es/light/20";
import Phone20 from "@carbon/icons/es/phone/20";

/** "Contact support" of the status screens: the same pop-up as the Dashboard sign-in page. */
export function StatusSupport(props: { label: string; locale: string }) {
  const { isDark } = dashTheme();
  const [open, setOpen] = createSignal(false);
  const [error, setError] = createSignal(false);
  const copy = () => statusSupportCopy(props.locale);
  const close = () => setOpen(false);
  const row = (icon: IconDescriptor, title: string, detail: string | undefined, end: IconDescriptor): JSX.Element => (
    <>
      <Icon icon={icon} size={20} class="kh-support-icon" />
      <span class="kh-support-names">
        <span class="kh-support-title">{title}</span>
        <Show when={detail}>
          <span class="kh-support-detail" dir="ltr">
            {detail}
          </span>
        </Show>
      </span>
      <Icon icon={end} class="kh-support-end" />
    </>
  );
  return (
    <>
      <Button data-kh-track="status_support.open"
        kind="tertiary"
        icon={Headset16}
        onClick={() => {
          setError(false);
          setOpen(true);
        }}
      >
        {props.label}
      </Button>
      <Show when={error()}>
        <p class="kh-status__error" role="alert">
          {copy().liveChatFailed}
        </p>
      </Show>
      <Show when={open()}>
        <Modal data-kh-track="status_support.dialog" heading={props.label} size="xs" passive class={`kh-support-dialog kh-carbon ${isDark() ? "cds--g100" : "cds--white"}`} closeLabel={copy().close} onClose={close}>
          <ul class="kh-support-list">
            <li>
              <a data-kh-track="status_support.email" class="kh-support-row" href={`mailto:${STATUS_SUPPORT_EMAIL}`} onClick={close}>
                {row(Email20, "Email", STATUS_SUPPORT_EMAIL, Launch16)}
              </a>
            </li>
            <li>
              <button data-kh-track="status_support.live_chat"
                type="button"
                class="kh-support-row"
                onClick={() => {
                  close();
                  openLiveChat({ onError: () => setError(true) });
                }}
              >
                {row(Chat20, copy().liveChat, undefined, ChevronRight16)}
              </button>
            </li>
            <li>
              <a data-kh-track="status_support.whatsapp" class="kh-support-row" href={STATUS_WHATSAPP_URL} target="_blank" rel="noopener noreferrer" onClick={close}>
                {row(Phone20, "WhatsApp", STATUS_WHATSAPP_NUMBER, Launch16)}
              </a>
            </li>
          </ul>
        </Modal>
      </Show>
    </>
  );
}

/** Top corner of the maintenance screen: the KmerHosting home page and the light/dark switch. */
export function StatusTools(props: { locale: string; homeLabel: string }) {
  const theme = dashTheme();
  const copy = () => statusSupportCopy(props.locale);
  return (
    <>
      <Button data-kh-track="status_tools.home" kind="ghost" iconOnly icon={Home20} href={STATUS_HOME_URL} label={props.homeLabel} align="bottom" />
      <Button data-kh-track="status_tools.light_theme" kind="ghost" iconOnly icon={theme.isDark() ? Light20 : Asleep20} label={theme.isDark() ? copy().lightTheme : copy().darkTheme} align="bottom" onClick={theme.toggle} />
    </>
  );
}

/** Link to the public status page, in the other top corner. */
export function StatusPageLink(props: { locale: string }) {
  return (
    <a data-kh-track="status_tools.status_page" class="kh-status__status-link" href={STATUS_PAGE_URL} target="_blank" rel="noopener noreferrer">
      {statusSupportCopy(props.locale).status}
      <Icon icon={Launch16} />
    </a>
  );
}
