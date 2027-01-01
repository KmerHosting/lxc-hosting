// Carbon Design System markup for Solid: the same elements and `cds--*` classes that
// @carbon/react rendered, styled by @carbon/styles (src/carbon.scss). Only the parts the pages
// use; this is not a component-by-component copy of @carbon/react.
import { say } from "@/portal-text";
import { For, Index, Show, createSignal, createUniqueId, onCleanup, splitProps, type JSX, type ParentProps } from "solid-js";
import { Dialog } from "@kobalte/core/dialog";
import { DropdownMenu } from "@kobalte/core/dropdown-menu";
import { currentDashTheme } from "@/components/dashboard/theme";
import { Icon, type IconDescriptor } from "./icon";
import Close16 from "@carbon/icons/es/close/16";
import Checkmark16 from "@carbon/icons/es/checkmark--filled/16";
import ErrorFilled20 from "@carbon/icons/es/error--filled/20";
import WarningFilled20 from "@carbon/icons/es/warning--filled/20";
import CheckmarkFilled20 from "@carbon/icons/es/checkmark--filled/20";
import InfoFilled20 from "@carbon/icons/es/information--filled/20";
import Copy16 from "@carbon/icons/es/copy/16";
import Search16 from "@carbon/icons/es/search/16";
import ChevronDown16 from "@carbon/icons/es/chevron--down/16";
import CheckmarkOutline16 from "@carbon/icons/es/checkmark--outline/16";
import View16 from "@carbon/icons/es/view/16";
import ViewOff16 from "@carbon/icons/es/view--off/16";

export type CarbonTheme = "white" | "g10" | "g90" | "g100";

/** A Carbon theme zone (`<Theme>`): a wrapper with the theme class. */
export function Theme(props: ParentProps<{ theme: CarbonTheme; class?: string; as?: "div" | "section" }>) {
  return <div class={`cds--${props.theme}${props.class ? ` ${props.class}` : ""} cds--layer-one`}>{props.children}</div>;
}

export function Grid(props: ParentProps<{ class?: string; narrow?: boolean; condensed?: boolean }>) {
  const cls = () => ["cds--css-grid", props.narrow && "cds--css-grid--narrow", props.condensed && "cds--css-grid--condensed", props.class].filter(Boolean).join(" ");
  return <div class={cls()}>{props.children}</div>;
}

type Span = number | { span: number; offset?: number };
function spanClasses(bp: string, value: Span | undefined) {
  if (value === undefined) return [];
  if (typeof value === "number") return [`cds--${bp}:col-span-${value}`];
  return [`cds--${bp}:col-span-${value.span}`, value.offset ? `cds--${bp}:col-start-${value.offset + 1}` : ""];
}

export function Column(props: ParentProps<{ sm?: Span; md?: Span; lg?: Span; class?: string }>) {
  const cls = () =>
    [...spanClasses("sm", props.sm), ...spanClasses("md", props.md), ...spanClasses("lg", props.lg), "cds--css-grid-column", props.class]
      .filter(Boolean)
      .join(" ");
  return <div class={cls()}>{props.children}</div>;
}

/** Usage key of a control (docs/tracking-registry.json): a fixed word, or a deliberate exclusion. */
export type Tracked = { "data-kh-track"?: string; "data-kh-notrack"?: boolean | "" };
/** The usage attributes passed on to the interactive element; `part` names one button of several. */
export function tracked(props: Tracked, part?: string): Tracked {
  if (props["data-kh-notrack"] !== undefined && props["data-kh-notrack"] !== false) return { "data-kh-notrack": "" };
  const key = props["data-kh-track"];
  return key ? { "data-kh-track": part ? `${key}.${part}` : key } : {};
}
/** Closing a message counts under one key for the whole app, except in excluded ones. */
const closeKey = (props: Tracked): Tracked => ("data-kh-notrack" in props ? tracked(props) : { "data-kh-track": "notification.close" });

export type ButtonKind = "primary" | "secondary" | "tertiary" | "ghost" | "danger" | "danger--ghost" | "danger--tertiary";
export type ButtonSize = "xs" | "sm" | "md" | "lg" | "xl";

export function buttonClass(kind: ButtonKind = "primary", size: ButtonSize = "lg", extra?: string, iconOnly = false) {
  const kindClass = kind.startsWith("danger") ? `cds--btn--danger${kind === "danger" ? "" : ` cds--btn--${kind}`}` : `cds--btn--${kind}`;
  return ["cds--btn", kindClass, size !== "lg" && `cds--btn--${size}`, `cds--layout--size-${size}`, iconOnly && "cds--btn--icon-only", extra].filter(Boolean).join(" ");
}

type ButtonProps = Tracked & {
  kind?: ButtonKind;
  size?: ButtonSize;
  href?: string;
  target?: string;
  rel?: string;
  icon?: IconDescriptor;
  iconOnly?: boolean;
  /** Icon-only: where the tooltip opens (Carbon's tooltipPosition/alignment, or IconButton's align). */
  align?: PopoverAlign;
  /** Icon-only: the icon as a plain child, as Carbon's IconButton renders it (no `cds--btn__icon`). */
  bareIcon?: boolean;
  label?: string;
  class?: string;
  type?: "button" | "submit" | "reset";
  disabled?: boolean;
  onClick?: (event: MouseEvent) => void;
  title?: string;
  children?: JSX.Element;
  "aria-label"?: string;
  "aria-expanded"?: boolean;
  "aria-pressed"?: boolean;
  "aria-disabled"?: boolean;
  "aria-hidden"?: boolean;
  tabIndex?: number;
  form?: string;
};

/**
 * Carbon button: `<a>` when it has an href, `<button>` otherwise; the icon comes after the text.
 * An icon-only button sits in Carbon's icon tooltip, which also names it (`aria-labelledby`).
 */
export function Button(props: ButtonProps) {
  const cls = () => buttonClass(props.kind, props.size, `${props.class ?? ""}${props.disabled ? " cds--btn--disabled" : ""}`.trim() || undefined, props.iconOnly);
  const icon = () => (props.icon ? <Icon icon={props.icon} size={16} class={props.iconOnly && props.bareIcon ? undefined : "cds--btn__icon"} /> : null);
  const element = (tooltipId?: string) => (
    <Show
      when={props.href && !props.disabled}
      fallback={
        <button
          type={props.type ?? "button"}
          {...tracked(props)}
          class={cls()}
          disabled={props.disabled}
          onClick={(event) => props.onClick?.(event)}
          title={props.title}
          aria-label={props["aria-label"]}
          aria-labelledby={tooltipId}
          aria-expanded={props["aria-expanded"]}
          aria-pressed={props["aria-pressed"]}
          aria-disabled={props["aria-disabled"]}
          aria-hidden={props["aria-hidden"]}
          tabIndex={props.tabIndex}
          form={props.form}
        >
          {props.iconOnly ? null : props.children}
          {icon()}
        </button>
      }
    >
      <a href={props.href} {...tracked(props)} class={cls()} target={props.target} rel={props.rel} title={props.title} aria-label={props["aria-label"]} aria-labelledby={tooltipId} onClick={(event) => props.onClick?.(event)}>
        {props.iconOnly ? null : props.children}
        {icon()}
      </a>
    </Show>
  );
  return (
    <Show when={props.iconOnly} fallback={element()}>
      <IconTooltip label={props.label ?? ""} align={props.align} disabled={props.disabled}>
        {(id) => element(id)}
      </IconTooltip>
    </Show>
  );
}

export type PopoverAlign = "top" | "top-start" | "top-end" | "bottom" | "bottom-start" | "bottom-end" | "left" | "left-start" | "left-end" | "right" | "right-start" | "right-end";

/**
 * Carbon's icon tooltip around one trigger: it opens on hover and keyboard focus and closes on
 * leave, blur, a click and Escape. `children` receives the tooltip id, for `aria-labelledby`.
 */
export function IconTooltip(props: { label: string; align?: PopoverAlign; disabled?: boolean; class?: string; children: (tooltipId: string) => JSX.Element }) {
  const id = createUniqueId();
  const [open, setOpen] = createSignal(false);
  let enter: ReturnType<typeof setTimeout> | undefined;
  let leave: ReturnType<typeof setTimeout> | undefined;
  const show = () => { clearTimeout(leave); enter = setTimeout(() => setOpen(true), 100); };
  const hide = (delay = 300) => { clearTimeout(enter); leave = setTimeout(() => setOpen(false), delay); };
  onCleanup(() => { clearTimeout(enter); clearTimeout(leave); });
  return (
    <span
      class={["cds--popover-container cds--popover--caret cds--popover--high-contrast", `cds--popover--${props.align ?? "top"}`, open() && "cds--popover--open", "cds--tooltip cds--icon-tooltip", props.disabled && "cds--icon-tooltip--disabled", props.class].filter(Boolean).join(" ")}
      onMouseEnter={show}
      onMouseLeave={() => hide()}
      onFocusIn={(event) => { if ((event.target as HTMLElement).matches(":focus-visible")) show(); }}
      onFocusOut={() => hide(0)}
      onMouseDown={() => hide(0)}
      onKeyDown={(event) => { if (event.key === "Escape") hide(0); }}
    >
      <div class="cds--tooltip-trigger__wrapper">{props.children(id)}</div>
      <span aria-hidden={open() ? "false" : "true"} id={id} role="tooltip" class="cds--popover">
        <span class="cds--popover-content cds--tooltip-content">{props.label}</span>
        <span class="cds--popover-caret" />
      </span>
    </span>
  );
}

export function Tile(props: ParentProps<Tracked & { class?: string; href?: string }>) {
  return (
    <Show when={props.href} fallback={<div class={`cds--tile${props.class ? ` ${props.class}` : ""}`}>{props.children}</div>}>
      <a href={props.href} {...tracked(props)} class={`cds--tile cds--tile--clickable cds--link${props.class ? ` ${props.class}` : ""}`}>
        {props.children}
      </a>
    </Show>
  );
}

export type TagType = "red" | "magenta" | "purple" | "blue" | "cyan" | "teal" | "green" | "gray" | "cool-gray" | "warm-gray" | "high-contrast" | "outline";
export function Tag(props: ParentProps<{ type?: TagType; size?: "sm" | "md" | "lg"; class?: string; title?: string }>) {
  return (
    <span class={`cds--tag cds--tag--${props.type ?? "gray"}${props.size && props.size !== "md" ? ` cds--tag--${props.size}` : ""}${props.class ? ` ${props.class}` : ""}`} title={props.title}>
      <span class="cds--tag__label">{props.children}</span>
    </span>
  );
}

export function CarbonLink(props: ParentProps<Tracked & { href: string; class?: string; target?: string; rel?: string; title?: string; "aria-label"?: string; inline?: boolean; size?: "sm" | "md" | "lg"; icon?: IconDescriptor; onClick?: (e: MouseEvent) => void }>) {
  return (
    <a
      href={props.href}
      {...tracked(props)}
      class={`cds--link${props.size && props.size !== "md" ? ` cds--link--${props.size}` : ""}${props.inline ? " cds--link--inline" : ""}${props.icon ? " cds--link--icon" : ""}${props.class ? ` ${props.class}` : ""}`}
      target={props.target}
      rel={props.rel}
      title={props.title}
      aria-label={props["aria-label"]}
      onClick={(event) => props.onClick?.(event)}
    >
      {props.children}
      <Show when={props.icon}>
        {(icon) => (
          <div class="cds--link__icon">
            <Icon icon={icon()} />
          </div>
        )}
      </Show>
    </a>
  );
}

type FieldProps = {
  id?: string;
  label: JSX.Element;
  hideLabel?: boolean;
  helper?: JSX.Element;
  invalid?: boolean;
  invalidText?: JSX.Element;
  size?: "sm" | "md" | "lg";
  class?: string;
};

export function TextInput(
  props: FieldProps & Omit<JSX.InputHTMLAttributes<HTMLInputElement>, "size" | "class"> & { value?: string; onValue?: (value: string) => void },
) {
  const [own, rest] = splitProps(props, ["id", "label", "hideLabel", "helper", "invalid", "invalidText", "size", "class", "onValue"]);
  const id = own.id ?? createUniqueId();
  return (
    <div class={`cds--form-item cds--text-input-wrapper${own.class ? ` ${own.class}` : ""}`}>
      <label for={id} class={`cds--label${own.hideLabel ? " cds--visually-hidden" : ""}`}>
        {own.label}
      </label>
      <div class={`cds--text-input__field-outer-wrapper`}>
        <div class="cds--text-input__field-wrapper" data-invalid={own.invalid ? "true" : undefined}>
          <Show when={own.invalid}>
            <Icon icon={WarningFilled20} size={16} class="cds--text-input__invalid-icon" />
          </Show>
          <input
            {...rest}
            id={id}
            class={`cds--text-input cds--text-input--${own.size ?? "md"} cds--layout--size-${own.size ?? "md"}${own.invalid ? " cds--text-input--invalid" : ""}`}
            aria-invalid={own.invalid ? "true" : undefined}
            onInput={(event) => own.onValue?.(event.currentTarget.value)}
          />
          <span class="cds--text-input__counter-alert" role="alert" aria-live="assertive" aria-atomic="true" />
        </div>
        <Show when={own.invalid && own.invalidText}>
          <div class="cds--form-requirement">{own.invalidText}</div>
        </Show>
        <Show when={!own.invalid && own.helper}>
          <div class="cds--form__helper-text">{own.helper}</div>
        </Show>
      </div>
    </div>
  );
}

export function TextArea(props: FieldProps & Omit<JSX.TextareaHTMLAttributes<HTMLTextAreaElement>, "class"> & { onValue?: (value: string) => void }) {
  const [own, rest] = splitProps(props, ["id", "label", "hideLabel", "helper", "invalid", "invalidText", "size", "class", "onValue"]);
  const id = own.id ?? createUniqueId();
  return (
    <div class={`cds--form-item${own.class ? ` ${own.class}` : ""}`}>
      <label for={id} class={`cds--label${own.hideLabel ? " cds--visually-hidden" : ""}`}>
        {own.label}
      </label>
      <div class="cds--text-area__wrapper" data-invalid={own.invalid ? "true" : undefined}>
        <textarea {...rest} id={id} class={`cds--text-area${own.invalid ? " cds--text-area--invalid" : ""}`} onInput={(event) => own.onValue?.(event.currentTarget.value)} />
        <span class="cds--text-area__counter-alert" role="alert" aria-live="assertive" aria-atomic="true" />
      </div>
      <Show when={own.invalid && own.invalidText}>
        <div class="cds--form-requirement">{own.invalidText}</div>
      </Show>
      <Show when={!own.invalid && own.helper}>
        <div class="cds--form__helper-text">{own.helper}</div>
      </Show>
    </div>
  );
}

export function Select(
  props: FieldProps & Tracked & {
    value: string;
    onChange: (value: string) => void;
    options: { value: string; text: string; disabled?: boolean }[];
    inline?: boolean;
    disabled?: boolean;
    name?: string;
  },
) {
  const id = props.id ?? createUniqueId();
  return (
    <div class={`cds--form-item${props.class ? ` ${props.class}` : ""}`}>
      <div class={`cds--select${props.inline ? " cds--select--inline" : ""}${props.invalid ? " cds--select--invalid" : ""}${props.disabled ? " cds--select--disabled" : ""}`}>
        <label for={id} class={`cds--label${props.hideLabel ? " cds--visually-hidden" : ""}`}>
          {props.label}
        </label>
        <div class="cds--select-input__wrapper" data-invalid={props.invalid ? "true" : undefined}>
          <select
            id={id}
            name={props.name}
            {...tracked(props)}
            class={`cds--select-input cds--select-input--${props.size ?? "md"} cds--layout--size-${props.size ?? "md"}`}
            value={props.value}
            disabled={props.disabled}
            onChange={(event) => props.onChange(event.currentTarget.value)}
          >
            <For each={props.options}>
              {(option) => (
                <option class="cds--select-option" value={option.value} disabled={option.disabled} selected={option.value === props.value}>
                  {option.text}
                </option>
              )}
            </For>
          </select>
          <Icon icon={ChevronDown16} class="cds--select__arrow" />
        </div>
        <Show when={props.invalid && props.invalidText}>
          <div class="cds--form-requirement">{props.invalidText}</div>
        </Show>
        <Show when={!props.invalid && props.helper}>
          <div class="cds--form__helper-text">{props.helper}</div>
        </Show>
      </div>
    </div>
  );
}

export function Checkbox(props: Tracked & { id?: string; label: JSX.Element; checked: boolean; onChange: (checked: boolean) => void; disabled?: boolean; class?: string; name?: string }) {
  const id = props.id ?? createUniqueId();
  return (
    <div class={`cds--form-item cds--checkbox-wrapper${props.class ? ` ${props.class}` : ""}`}>
      <input
        type="checkbox"
        id={id}
        name={props.name}
        {...tracked(props)}
        class="cds--checkbox"
        checked={props.checked}
        disabled={props.disabled}
        onChange={(event) => props.onChange(event.currentTarget.checked)}
      />
      <label for={id} class="cds--checkbox-label">
        <span class="cds--checkbox-label-text">{props.label}</span>
      </label>
    </div>
  );
}

/** Carbon Toggle (the `Switch` of @carbon/react's toggle). */
export function Toggle(props: Tracked & { id?: string; label: JSX.Element; hideLabel?: boolean; on: boolean; onToggle: (on: boolean) => void; disabled?: boolean; size?: "sm" | "md"; labelA?: string; labelB?: string }) {
  const id = props.id ?? createUniqueId();
  return (
    <div class="cds--toggle">
      <button
        type="button"
        role="switch"
        {...tracked(props)}
        id={id}
        class="cds--toggle__button"
        aria-checked={props.on}
        disabled={props.disabled}
        aria-labelledby={`${id}-label`}
        onClick={() => props.onToggle(!props.on)}
      />
      <label for={id} class="cds--toggle__label">
        <span id={`${id}-label`} class={`cds--toggle__label-text${props.hideLabel ? " cds--visually-hidden" : ""}`}>
          {props.label}
        </span>
        <div class={`cds--toggle__appearance${props.size === "sm" ? " cds--toggle__appearance--sm" : ""}`}>
          <div class={`cds--toggle__switch${props.on ? " cds--toggle__switch--checked" : ""}`}>
            <Show when={props.size === "sm"}>
              <Icon icon={Checkmark16} size={6} class="cds--toggle__check" />
            </Show>
          </div>
          <span class="cds--toggle__text" aria-hidden="true">
            {props.on ? (props.labelB ?? "On") : (props.labelA ?? "Off")}
          </span>
        </div>
      </label>
    </div>
  );
}

const NOTIFICATION_ICONS: Record<string, IconDescriptor> = {
  error: ErrorFilled20,
  warning: WarningFilled20,
  success: CheckmarkFilled20,
  info: InfoFilled20,
};
export type NotificationKind = "error" | "warning" | "success" | "info";

export function InlineNotification(props: Tracked & {
  kind: NotificationKind;
  title?: JSX.Element;
  subtitle?: JSX.Element;
  lowContrast?: boolean;
  hideCloseButton?: boolean;
  onClose?: () => void;
  class?: string;
  children?: JSX.Element;
  role?: "status" | "alert" | "log";
}) {
  return (
    <div
      class={`cds--inline-notification cds--inline-notification--${props.kind}${props.lowContrast ? " cds--inline-notification--low-contrast" : ""}${props.hideCloseButton || !props.onClose ? " cds--inline-notification--hide-close-button" : ""}${props.class ? ` ${props.class}` : ""}`}
      role={props.role ?? "status"}
    >
      <div class="cds--inline-notification__details">
        <Icon icon={NOTIFICATION_ICONS[props.kind]} size={20} class="cds--inline-notification__icon" title={`${props.kind} icon`} />
        <div class="cds--inline-notification__text-wrapper">
          <Show when={props.title}>
            <div class="cds--inline-notification__title">{props.title}</div>
          </Show>
          <Show when={props.subtitle}>
            <div class="cds--inline-notification__subtitle">{props.subtitle}</div>
          </Show>
          {props.children}
        </div>
      </div>
      <Show when={props.onClose && !props.hideCloseButton}>
        <button type="button" {...closeKey(props)} class="cds--inline-notification__close-button" aria-label={say("Close notification")} onClick={() => props.onClose?.()}>
          <Icon icon={Close16} class="cds--inline-notification__close-icon" />
        </button>
      </Show>
    </div>
  );
}

export function ActionableNotification(props: Tracked & {
  kind: NotificationKind;
  title?: JSX.Element;
  subtitle?: JSX.Element;
  lowContrast?: boolean;
  inline?: boolean;
  actionLabel?: string;
  onAction?: () => void;
  hideCloseButton?: boolean;
  onClose?: () => void;
  class?: string;
  role?: "alertdialog" | "status" | "alert";
  "aria-label"?: string;
  children?: JSX.Element;
}) {
  return (
    <div
      aria-label={props["aria-label"]}
      class={`cds--actionable-notification cds--actionable-notification--${props.kind}${props.lowContrast ? " cds--actionable-notification--low-contrast" : ""}${props.inline ? "" : " cds--actionable-notification--toast"}${props.hideCloseButton || !props.onClose ? " cds--actionable-notification--hide-close-button" : ""}${props.class ? ` ${props.class}` : ""}`}
      role={props.role ?? "alertdialog"}
    >
      <div class="cds--actionable-notification__details">
        <Icon icon={NOTIFICATION_ICONS[props.kind]} size={20} class="cds--inline-notification__icon" title={`${props.kind} icon`} />
        <div class="cds--actionable-notification__text-wrapper">
          <div class="cds--actionable-notification__content">
            <Show when={props.title}>
              <div class="cds--actionable-notification__title">{props.title}</div>
            </Show>
            <Show when={props.subtitle}>
              <div class="cds--actionable-notification__subtitle">{props.subtitle}</div>
            </Show>
            {props.children}
          </div>
        </div>
      </div>
      <div class="cds--actionable-notification__button-wrapper">
        <Show when={props.actionLabel}>
          <Button kind={props.inline ? "ghost" : "tertiary"} size="sm" {...tracked(props)} class="cds--actionable-notification__action-button" onClick={() => props.onAction?.()}>
            {props.actionLabel}
          </Button>
        </Show>
        <Show when={props.onClose && !props.hideCloseButton}>
          <button type="button" {...closeKey(props)} class="cds--actionable-notification__close-button" aria-label={say("Close notification")} onClick={() => props.onClose?.()}>
            <Icon icon={Close16} class="cds--actionable-notification__close-icon" />
          </button>
        </Show>
      </div>
    </div>
  );
}

export function InlineLoading(props: { description?: JSX.Element; status?: "active" | "finished" | "error"; class?: string }) {
  return (
    <div class={`cds--inline-loading${props.class ? ` ${props.class}` : ""}`} aria-live="assertive">
      <div class="cds--inline-loading__animation">
        <Show
          when={props.status === "finished"}
          fallback={
            <div class={`cds--loading cds--loading--small${props.status === "error" ? " cds--loading--stop" : ""}`}>
              <svg class="cds--loading__svg" viewBox="0 0 100 100">
                <circle class="cds--loading__background" cx="50%" cy="50%" r="42" />
                <circle class="cds--loading__stroke" cx="50%" cy="50%" r="42" />
              </svg>
            </div>
          }
        >
          <Icon icon={CheckmarkFilled20} size={16} class="cds--inline-loading__checkmark-container" />
        </Show>
      </div>
      <Show when={props.description}>
        <div class="cds--inline-loading__text">{props.description}</div>
      </Show>
    </div>
  );
}

/** Carbon ContentSwitcher: buttons with the selected one marked; SwitcherThumbs animates it. */
export function ContentSwitcher(props: Tracked & {
  items: { name: string; text: JSX.Element; disabled?: boolean }[];
  selected: string;
  onChange: (name: string) => void;
  size?: "sm" | "md" | "lg";
  class?: string;
  label?: string;
  lowContrast?: boolean;
}) {
  return (
    <div
      class={`cds--content-switcher${props.size && props.size !== "md" ? ` cds--content-switcher--${props.size}` : ""}${props.lowContrast ? " cds--content-switcher--low-contrast" : ""}${props.class ? ` ${props.class}` : ""}`}
      role="tablist"
      aria-label={props.label}
    >
      <For each={props.items}>
        {(item) => (
          <button
            type="button"
            role="tab"
            {...tracked(props)}
            class={`cds--content-switcher-btn${item.name === props.selected ? " cds--content-switcher--selected" : ""}`}
            aria-selected={item.name === props.selected}
            tabIndex={item.name === props.selected ? 0 : -1}
            disabled={item.disabled}
            onClick={() => props.onChange(item.name)}
          >
            <span class="cds--content-switcher__label" title={typeof item.text === "string" ? item.text : undefined}>
              {item.text}
            </span>
          </button>
        )}
      </For>
    </div>
  );
}

/** Icon button that copies a text and shows a check mark for two seconds. */
export function CopyButton(props: Tracked & { text: string; label?: string; feedback?: string; class?: string }) {
  const [copied, setCopied] = createSignal(false);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(props.text);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 2000);
    } catch {
      /* the text stays selectable */
    }
  };
  return (
    <button type="button" {...tracked(props)} class={`cds--copy-btn${props.class ? ` ${props.class}` : ""}`} onClick={() => void copy()} aria-label={props.label ?? say("Copy to clipboard")}>
      <Show when={copied()} fallback={<Icon icon={Copy16} class="cds--snippet__icon" />}>
        <Icon icon={Checkmark16} class="cds--snippet__icon" />
      </Show>
      <span class="cds--assistive-text">{copied() ? (props.feedback ?? say("Copied!")) : (props.label ?? say("Copy"))}</span>
    </button>
  );
}

export function CodeSnippet(props: Tracked & { code: string; type?: "single" | "inline" | "multi"; copyLabel?: string; feedback?: string; class?: string; hideCopyButton?: boolean }) {
  const [copied, setCopied] = createSignal(false);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(props.code);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 2000);
    } catch {
      /* the text stays selectable */
    }
  };
  return (
    <Show
      when={props.type !== "inline"}
      fallback={
        <button type="button" {...tracked(props)} class={`cds--snippet cds--snippet--inline${props.class ? ` ${props.class}` : ""}`} onClick={() => void copy()} aria-label={props.copyLabel ?? say("Copy to clipboard")}>
          <code>{props.code}</code>
        </button>
      }
    >
      <div class={`cds--snippet cds--snippet--${props.type ?? "single"}${props.class ? ` ${props.class}` : ""}`}>
        <div class="cds--snippet-container" role="textbox" tabIndex={0} aria-readonly="true" aria-label={props.copyLabel}>
          <pre>
            <code>{props.code}</code>
          </pre>
        </div>
        <Show when={!props.hideCopyButton}>
          <CopyButton {...tracked(props)} class="cds--snippet-button" text={props.code} label={props.copyLabel} feedback={props.feedback} />
        </Show>
      </div>
    </Show>
  );
}

export function Search(props: { id?: string; label: string; placeholder?: string; value: string; onValue: (value: string) => void; size?: "sm" | "md" | "lg"; class?: string; autofocus?: boolean }) {
  const id = props.id ?? createUniqueId();
  return (
    <div class={`cds--search cds--search--${props.size ?? "md"}${props.class ? ` ${props.class}` : ""}`} role="search">
      <div class="cds--search-magnifier" aria-hidden="true">
        <Icon icon={Search16} class="cds--search-magnifier-icon" />
      </div>
      <label for={id} class="cds--label cds--visually-hidden">
        {props.label}
      </label>
      <input
        id={id}
        type="search"
        role="searchbox"
        class="cds--search-input"
        placeholder={props.placeholder}
        value={props.value}
        autofocus={props.autofocus}
        onInput={(event) => props.onValue(event.currentTarget.value)}
      />
      <button
        type="button"
        class={`cds--search-close${props.value ? "" : " cds--search-close--hidden"}`}
        data-kh-notrack=""
        aria-label={say("Clear search input")}
        onClick={() => props.onValue("")}
      >
        <Icon icon={Close16} />
      </button>
    </div>
  );
}

/** Carbon modal on a Kobalte dialog (focus trap, Escape, scroll lock). Render it inside <Show>. */
export function Modal(props: Tracked & {
  heading: JSX.Element;
  label?: JSX.Element;
  onClose: () => void;
  primaryText?: string;
  secondaryText?: string;
  onPrimary?: () => void;
  /** The secondary button; closes the modal when absent (onSecondarySubmit in @carbon/react). */
  onSecondary?: () => void;
  primaryDisabled?: boolean;
  danger?: boolean;
  size?: "xs" | "sm" | "md" | "lg";
  passive?: boolean;
  class?: string;
  children?: JSX.Element;
  closeLabel?: string;
}) {
  // Drawn on <body>, outside the page's theme: carry the theme here, unless the caller already does.
  const themeClass = () => (props.class?.includes("kh-carbon") ? "" : ` kh-carbon cds--${currentDashTheme()}`);
  return (
    <Dialog open onOpenChange={(open) => !open && props.onClose()} modal>
      <Dialog.Portal>
        <div data-kh-zone="dialog" data-kh-notrack={tracked(props)["data-kh-notrack"]} class={`cds--modal is-visible${props.danger ? " cds--modal--danger" : ""}${themeClass()}${props.class ? ` ${props.class}` : ""}`}>
          <Dialog.Content class={`cds--modal-container${props.size && props.size !== "md" ? ` cds--modal-container--${props.size}` : ""}`}>
            <div class="cds--modal-header">
              <Show when={props.label}>
                <h2 class="cds--modal-header__label">{props.label}</h2>
              </Show>
              <Dialog.Title as="h3" class="cds--modal-header__heading">
                {props.heading}
              </Dialog.Title>
              <div class="cds--modal-close-button">
                <Dialog.CloseButton {...tracked(props, "close")} class="cds--modal-close" aria-label={props.closeLabel ?? say("Close")}>
                  <Icon icon={Close16} size={20} class="cds--modal-close__icon" />
                </Dialog.CloseButton>
              </div>
            </div>
            <div class="cds--modal-content">{props.children}</div>
            <Show when={!props.passive}>
              <div class="cds--modal-footer cds--btn-set">
                <Show when={props.secondaryText}>
                  <Button kind="secondary" {...tracked(props, "cancel")} onClick={() => (props.onSecondary ? props.onSecondary() : props.onClose())}>
                    {props.secondaryText}
                  </Button>
                </Show>
                <Button {...tracked(props, "confirm")} kind={props.danger ? "danger" : "primary"} disabled={props.primaryDisabled} onClick={() => props.onPrimary?.()}>
                  {props.primaryText}
                </Button>
              </div>
            </Show>
          </Dialog.Content>
        </div>
      </Dialog.Portal>
    </Dialog>
  );
}

/** Carbon accordion with native <details>, which keeps it keyboard accessible without script. */
export function Accordion(props: Tracked & { items: { title: JSX.Element; content: JSX.Element; open?: boolean }[]; class?: string; size?: "sm" | "md" | "lg" }) {
  return (
    <ul class={`cds--accordion cds--accordion--start cds--accordion--${props.size ?? "md"} cds--layout--size-${props.size ?? "md"}${props.class ? ` ${props.class}` : ""}`}>
      <For each={props.items}>
        {(item) => {
          const [open, setOpen] = createSignal(!!item.open);
          const id = createUniqueId();
          return (
            <li class={`cds--accordion__item${open() ? " cds--accordion__item--active" : ""}`}>
              <button type="button" {...tracked(props)} class="cds--accordion__heading" aria-expanded={open()} aria-controls={id} onClick={() => setOpen(!open())}>
                <Icon icon={ChevronDown16} class="cds--accordion__arrow" />
                <div class="cds--accordion__title">{item.title}</div>
              </button>
              <div id={id} class="cds--accordion__wrapper">
                <div class="cds--accordion__content">{item.content}</div>
              </div>
            </li>
          );
        }}
      </For>
    </ul>
  );
}

/** Carbon data table markup (the @carbon/react Table family without its React state). */
export function Table(props: ParentProps<{ class?: string; size?: "xs" | "sm" | "md" | "lg" | "xl"; useZebraStyles?: boolean; "aria-label"?: string }>) {
  return (
    <div class="cds--data-table-content">
      <table
        class={`cds--data-table cds--data-table--${props.size ?? "lg"}${props.useZebraStyles ? " cds--data-table--zebra" : ""}${props.class ? ` ${props.class}` : ""}`}
        aria-label={props["aria-label"]}
      >
        {props.children}
      </table>
    </div>
  );
}
export function TableHead(props: ParentProps) {
  return <thead>{props.children}</thead>;
}
export function TableBody(props: ParentProps) {
  return <tbody aria-live="polite">{props.children}</tbody>;
}
export function TableRow(props: ParentProps<{ class?: string }>) {
  return <tr class={props.class}>{props.children}</tr>;
}
export function TableHeader(props: ParentProps<{ class?: string; scope?: "col" | "row"; id?: string }>) {
  return (
    <th scope={props.scope ?? "col"} class={props.class} id={props.id}>
      <div class="cds--table-header-label">{props.children}</div>
    </th>
  );
}
export function TableCell(props: ParentProps<{ class?: string; colSpan?: number }>) {
  return (
    <td class={props.class} colSpan={props.colSpan}>
      {props.children}
    </td>
  );
}

/** Carbon progress indicator; a step is clickable when `canSelect` allows it. */
export function ProgressIndicator(props: Tracked & { steps: readonly string[]; current: number; onSelect?: (index: number) => void; canSelect?: (index: number) => boolean; class?: string; spaceEqually?: boolean }) {
  return (
    <ul class={`cds--progress${props.spaceEqually ? " cds--progress--space-equal" : ""}${props.class ? ` ${props.class}` : ""}`}>
      <For each={props.steps}>
        {(label, index) => {
          const state = () => (index() < props.current ? "complete" : index() === props.current ? "current" : "incomplete");
          const clickable = () => index() !== props.current && (props.canSelect ? props.canSelect(index()) : Boolean(props.onSelect));
          return (
            <li class={`cds--progress-step cds--progress-step--${state()}`}>
              <button
                type="button"
                {...tracked(props)}
                class={`cds--progress-step-button${clickable() ? "" : " cds--progress-step-button--unclickable"}`}
                aria-disabled={false}
                tabIndex={clickable() ? 0 : -1}
                title={label}
                onClick={() => clickable() && props.onSelect?.(index())}
              >
                <Show
                  when={state() === "complete"}
                  fallback={
                    <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
                      <Show when={state() === "current"} fallback={<path d="M8 1C4.1 1 1 4.1 1 8s3.1 7 7 7 7-3.1 7-7-3.1-7-7-7zm0 13c-3.3 0-6-2.7-6-6s2.7-6 6-6 6 2.7 6 6-2.7 6-6 6z" />}>
                        <path d="M 7, 7 m -7, 0 a 7,7 0 1,0 14,0 a 7,7 0 1,0 -14,0" />
                      </Show>
                    </svg>
                  }
                >
                  <Icon icon={CheckmarkOutline16} />
                </Show>
                <div class="cds--progress-text">
                  <p class="cds--progress-label">{label}</p>
                </div>
                <span class="cds--progress-line" />
              </button>
            </li>
          );
        }}
      </For>
    </ul>
  );
}

/** Group of selectable Carbon tiles backed by radio inputs (Carbon's TileGroup + RadioTile). */
export function TileGroup<T extends string>(props: Tracked & {
  name: string;
  legend: JSX.Element;
  value: T;
  onChange: (value: T) => void;
  options: readonly { value: T; disabled?: boolean; class?: string; content: JSX.Element }[];
  class?: string;
}) {
  return (
    <fieldset class={`cds--tile-group${props.class ? ` ${props.class}` : ""}`}>
      <legend class="cds--label">{props.legend}</legend>
      <div>
        <For each={props.options}>
          {(option) => {
            const id = `${props.name}-${option.value}`;
            const selected = () => props.value === option.value;
            return (
              <>
                <input
                  type="radio"
                  {...tracked(props)}
                  class="cds--tile-input"
                  id={id}
                  name={props.name}
                  value={option.value}
                  checked={selected()}
                  disabled={option.disabled}
                  tabIndex={option.disabled ? undefined : selected() ? 0 : -1}
                  onChange={() => props.onChange(option.value)}
                />
                <label
                  for={id}
                  class={`cds--tile cds--tile--selectable${selected() ? " cds--tile--is-selected" : ""}${option.disabled ? " cds--tile--disabled" : ""}${option.class ? ` ${option.class}` : ""}`}
                >
                  <span class="cds--tile__checkmark">
                    <Icon icon={Checkmark16} />
                  </span>
                  <span class="cds--tile-content">{option.content}</span>
                </label>
              </>
            );
          }}
        </For>
      </div>
    </fieldset>
  );
}

/** Carbon radio button group. */
export function RadioButtonGroup(props: Tracked & {
  name: string;
  legend: JSX.Element;
  value: string;
  onChange: (value: string) => void;
  options: readonly { value: string; label: JSX.Element; id?: string; disabled?: boolean }[];
  orientation?: "horizontal" | "vertical";
  class?: string;
}) {
  return (
    <fieldset class={`cds--radio-button-group cds--radio-button-group--${props.orientation ?? "horizontal"}${props.class ? ` ${props.class}` : ""}`}>
      <legend class="cds--label">{props.legend}</legend>
      <For each={props.options}>
        {(option) => {
          const id = option.id ?? `${props.name}-${option.value}`;
          return (
            <div class="cds--radio-button-wrapper">
              <input
                type="radio"
                {...tracked(props)}
                class="cds--radio-button"
                id={id}
                name={props.name}
                value={option.value}
                checked={props.value === option.value}
                disabled={option.disabled}
                onChange={() => props.onChange(option.value)}
              />
              <label for={id} class="cds--radio-button__label">
                <span class="cds--radio-button__appearance" />
                <span class="cds--radio-button__label-text">{option.label}</span>
              </label>
            </div>
          );
        }}
      </For>
    </fieldset>
  );
}

export type OverflowItem = { text: JSX.Element; onSelect: () => void; disabled?: boolean; divider?: boolean; danger?: boolean; current?: boolean };

/** Carbon overflow menu on Kobalte's dropdown menu. Rendered in place (no portal) so the menu keeps
 * the Carbon theme of the page around it. */
export function OverflowMenu(props: Tracked & { label: string; trigger: JSX.Element; items: OverflowItem[]; size?: "sm" | "md" | "lg"; class?: string; menuClass?: string; onOpen?: () => void }) {
  const size = () => props.size ?? "md";
  return (
    <DropdownMenu placement="bottom-end" gutter={0} onOpenChange={(open) => open && props.onOpen?.()}>
      {/* As Carbon's OverflowMenu: the trigger is an icon button with its label as tooltip. */}
      <IconTooltip label={props.label}>
        {(id) => (
          <DropdownMenu.Trigger {...tracked(props)} class={`cds--overflow-menu cds--overflow-menu--${size()}${props.class ? ` ${props.class}` : ""}`} aria-labelledby={id}>
            {props.trigger}
          </DropdownMenu.Trigger>
        )}
      </IconTooltip>
      <DropdownMenu.Content
        class={`cds--overflow-menu-options cds--overflow-menu-options--open cds--overflow-menu--flip cds--overflow-menu-options--${size()}${props.menuClass ? ` ${props.menuClass}` : ""}`}
      >
        <For each={props.items}>
          {(item) => (
            <DropdownMenu.Item
              as="li"
              {...tracked(props)}
              class={`cds--overflow-menu-options__option${item.disabled ? " cds--overflow-menu-options__option--disabled" : ""}${item.divider ? " cds--overflow-menu--divider" : ""}${item.danger ? " cds--overflow-menu-options__option--danger" : ""}`}
              disabled={item.disabled}
              aria-current={item.current ? "true" : undefined}
              onSelect={() => item.onSelect()}
            >
              <span class="cds--overflow-menu-options__btn">
                <span class="cds--overflow-menu-options__option-content">{item.text}</span>
              </span>
            </DropdownMenu.Item>
          )}
        </For>
      </DropdownMenu.Content>
    </DropdownMenu>
  );
}

/** Carbon SkeletonText. */
export function SkeletonText(props: { width?: string; heading?: boolean }) {
  return <p class={`cds--skeleton__text${props.heading ? " cds--skeleton__heading" : ""}`} style={{ width: props.width ?? "100%" }} />;
}

/** Carbon Tabs (line style, automatic activation): the tab list, then every panel with the
 * inactive ones hidden, as @carbon/react renders them. Arrow keys, Home and End move between tabs. */
export function Tabs(props: Tracked & { tabs: JSX.Element[]; panels: JSX.Element[]; label: string; class?: string; panelClass?: string; selected?: number; onChange?: (index: number) => void }) {
  const base = createUniqueId();
  const [own, setOwn] = createSignal(0);
  const selected = () => props.selected ?? own();
  const select = (index: number) => {
    setOwn(index);
    props.onChange?.(index);
  };
  let list: HTMLDivElement | undefined;
  const onKeyDown = (event: KeyboardEvent) => {
    const count = props.tabs.length;
    let next = -1;
    if (event.key === "ArrowRight") next = (selected() + 1) % count;
    else if (event.key === "ArrowLeft") next = (selected() - 1 + count) % count;
    else if (event.key === "Home") next = 0;
    else if (event.key === "End") next = count - 1;
    if (next < 0) return;
    event.preventDefault();
    select(next);
    list?.querySelectorAll<HTMLButtonElement>("[role=tab]")[next]?.focus();
  };
  return (
    <>
      <div class={`cds--tabs${props.class ? ` ${props.class}` : ""}`}>
        <div class="cds--tab--list" role="tablist" data-kh-zone="tabs" aria-label={props.label} ref={list} onKeyDown={onKeyDown}>
          <Index each={props.tabs}>
            {(tab, index) => (
              <button
                type="button"
                role="tab"
                {...tracked(props)}
                id={`${base}-tab-${index}`}
                aria-controls={`${base}-panel-${index}`}
                aria-selected={selected() === index}
                tabIndex={selected() === index ? 0 : -1}
                class={`cds--tabs__nav-item cds--tabs__nav-link${selected() === index ? " cds--tabs__nav-item--selected" : ""}`}
                onClick={() => select(index)}
              >
                <div class="cds--tabs__nav-item-label-wrapper">
                  <span class="cds--tabs__nav-item-label">{tab()}</span>
                </div>
              </button>
            )}
          </Index>
        </div>
      </div>
      <Index each={props.panels}>
        {(panel, index) => (
          <div
            role="tabpanel"
            id={`${base}-panel-${index}`}
            aria-labelledby={`${base}-tab-${index}`}
            tabIndex={0}
            hidden={selected() !== index}
            class={`cds--tab-content${props.panelClass ? ` ${props.panelClass}` : ""}`}
          >
            {panel()}
          </div>
        )}
      </Index>
    </>
  );
}

/** Carbon ProgressBar (big, determinate). */
export function ProgressBar(props: { label: string; hideLabel?: boolean; value: number; max?: number; status?: "active" | "error"; helperText?: JSX.Element }) {
  const id = createUniqueId();
  const max = () => props.max ?? 100;
  const ratio = () => Math.min(1, Math.max(0, props.value / max()));
  return (
    <div class={`cds--progress-bar cds--progress-bar--big cds--progress-bar--default${props.status === "error" ? " cds--progress-bar--error" : ""}`}>
      <div class={`cds--progress-bar__label${props.hideLabel ? " cds--visually-hidden" : ""}`} id={`${id}-label`}>
        <span class="cds--progress-bar__label-text">{props.label}</span>
      </div>
      <div
        class="cds--progress-bar__track"
        role="progressbar"
        aria-invalid={props.status === "error"}
        aria-labelledby={`${id}-label`}
        aria-describedby={props.helperText ? `${id}-helper` : undefined}
        aria-valuemin={0}
        aria-valuemax={max()}
        aria-valuenow={props.value}
      >
        <div class="cds--progress-bar__bar" style={{ transform: `scaleX(${ratio()})` }} />
      </div>
      <Show when={props.helperText}>
        <div id={`${id}-helper`} class="cds--progress-bar__helper-text">
          {props.helperText}
        </div>
      </Show>
    </div>
  );
}

/** Carbon NumberInput without steppers (hideSteppers): the raw text goes to onValue, so an
 * empty field stays empty (allowEmpty). */
export function NumberInput(props: {
  id?: string;
  label: JSX.Element;
  hideLabel?: boolean;
  helper?: JSX.Element;
  placeholder?: string;
  min?: number;
  max?: number;
  value: number | string;
  onValue: (value: string) => void;
  disabled?: boolean;
  required?: boolean;
  size?: "sm" | "md" | "lg";
}) {
  const id = props.id ?? createUniqueId();
  return (
    <div class="cds--form-item">
      <div class={`cds--number cds--number--nosteppers${props.helper ? " cds--number--helpertext" : ""}${props.size ? ` cds--number--${props.size}` : ""}`}>
        <label for={id} class={`cds--label${props.hideLabel ? " cds--visually-hidden" : ""}${props.disabled ? " cds--label--disabled" : ""}`}>
          {props.label}
        </label>
        <div class="cds--number__input-wrapper cds--number__input-wrapper--nosteppers">
          <input
            id={id}
            type="number"
            min={props.min}
            max={props.max}
            placeholder={props.placeholder}
            value={props.value}
            disabled={props.disabled}
            required={props.required}
            onInput={(event) => props.onValue(event.currentTarget.value)}
          />
        </div>
        <Show when={props.helper}>
          <div class={`cds--form__helper-text${props.disabled ? " cds--form__helper-text--disabled" : ""}`}>{props.helper}</div>
        </Show>
      </div>
    </div>
  );
}

/** Carbon PasswordInput: a text input with a show / hide button. */
export function PasswordInput(props: Tracked & {
  id?: string;
  label: JSX.Element;
  value: string;
  onValue: (value: string) => void;
  minLength?: number;
  maxLength?: number;
  autocomplete?: string;
  disabled?: boolean;
  hideLabel?: boolean;
  placeholder?: string;
  leadingIcon?: JSX.Element;
}) {
  const id = props.id ?? createUniqueId();
  const [shown, setShown] = createSignal(false);
  return (
    <div class={`cds--form-item cds--text-input-wrapper cds--password-input-wrapper${props.leadingIcon ? " kh-field--icon" : ""}`}>
      <label for={id} class={`cds--label${props.hideLabel ? " cds--visually-hidden" : ""}`}>
        {props.label}
      </label>
      <div class="cds--text-input__field-outer-wrapper">
        <div class="cds--text-input__field-wrapper">
          <Show when={props.leadingIcon}>
            <span class="kh-field-icon" aria-hidden="true">
              {props.leadingIcon}
            </span>
          </Show>
          <input
            id={id}
            placeholder={props.placeholder}
            type={shown() ? "text" : "password"}
            class="cds--text-input cds--password-input cds--text-input--md cds--layout--size-md"
            value={props.value}
            minLength={props.minLength}
            maxLength={props.maxLength}
            autocomplete={props.autocomplete}
            disabled={props.disabled}
            onInput={(event) => props.onValue(event.currentTarget.value)}
          />
          <button
            type="button"
            data-kh-notrack=""
            class="cds--text-input--password__visibility__toggle cds--btn cds--tooltip__trigger cds--tooltip--a11y"
            aria-label={shown() ? say("Hide password") : say("Show password")}
            title={shown() ? say("Hide password") : say("Show password")}
            disabled={props.disabled}
            onClick={() => setShown(!shown())}
          >
            <Icon icon={shown() ? ViewOff16 : View16} class="cds--icon-visibility-off" />
          </button>
        </div>
      </div>
    </div>
  );
}
