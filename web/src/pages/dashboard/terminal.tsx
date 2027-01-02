import { say, sayServer } from "@/portal-text";
import { Show, createEffect, createSignal, on, onCleanup, onMount } from "solid-js";
import { useParams } from "@solidjs/router";
import type { Terminal as XTerm } from "@xterm/xterm";
import { Button, IconTooltip, Modal, OverflowMenu, TextInput, buttonClass } from "@/components/ui/carbon";
import { Icon, type IconDescriptor } from "@/components/ui/icon";
import { FeedbackToasts, PageBreadcrumb, PageHeader, StatusDot } from "@/components/dashboard/ui";
import { currentDashboardUiCopy } from "@/lxc-dashboard-ui-i18n";
import { currentDashboardCopy } from "@/lxc-dashboard-i18n";
import { bufferText, copyText, downloadBlob, inputChunks, lightTerminalTheme, screenshotPng, sessionEndText, terminalFont, terminalTheme } from "@/lib/terminal-tools";
import Asleep16 from "@carbon/icons/es/asleep/16";
import Camera16 from "@carbon/icons/es/camera/16";
import Checkmark16 from "@carbon/icons/es/checkmark/16";
import ChevronDown16 from "@carbon/icons/es/chevron--down/16";
import Copy16 from "@carbon/icons/es/copy/16";
import Light16 from "@carbon/icons/es/light/16";
import Maximize16 from "@carbon/icons/es/maximize/16";
import Minimize16 from "@carbon/icons/es/minimize/16";
import OverflowMenuVertical16 from "@carbon/icons/es/overflow-menu--vertical/16";
import Paste16 from "@carbon/icons/es/paste/16";
import Renew16 from "@carbon/icons/es/renew/16";
import TextSelection16 from "@carbon/icons/es/text--selection/16";
import UserAvatar16 from "@carbon/icons/es/user--avatar/16";
import { portalFetch } from "@/lib/portal-fetch";

type Connection = "connecting" | "connected" | "disconnected" | "unavailable";

const LIGHT_KEY = "kh.terminal.light";
const FONT_KEY = "kh.terminal.font";
const MIN_FONT = 10;
const MAX_FONT = 24;
const LINUX_USER = /^[a-z_][a-z0-9_-]{0,31}$/;

function stored(key: string) {
  try {
    return window.localStorage.getItem(key);
  } catch {
    return null;
  }
}

function remember(key: string, value: string) {
  try {
    window.localStorage.setItem(key, value);
  } catch {
    // Private browsing: the choice simply lasts for this visit.
  }
}

/** Ghost icon button with its label as tooltip, like Carbon's IconButton. */
function ToolButton(props: { label: string; icon: IconDescriptor; onClick: () => void; off?: boolean }) {
  return (
    <IconTooltip label={props.label} align="bottom">
      {(id) => (
        <button data-kh-notrack
          type="button"
          class={buttonClass("ghost", "sm", props.off ? "kd-terminal-tool--off" : undefined, true)}
          aria-labelledby={id}
          aria-disabled={props.off || undefined}
          onClick={() => props.onClick()}
        >
          <Icon icon={props.icon} />
        </button>
      )}
    </IconTooltip>
  );
}

export default function WebTerminal() {
  const params = useParams();
  const id = () => params.id ?? "";
  const ui = () => currentDashboardUiCopy();
  const dashboardCopy = () => currentDashboardCopy();
  let hostRef: HTMLDivElement | undefined;
  const [terminal, setTerminal] = createSignal<XTerm | null>(null);
  let resizeTerminal: (() => void) | null = null;
  const [connection, setConnection] = createSignal<Connection>("connecting");
  // Bumped by Reconnect: the effect below closes the old session and opens a new one.
  const [session, setSession] = createSignal(0);
  const [light, setLight] = createSignal(stored(LIGHT_KEY) === "1");
  const initialFont = Number(stored(FONT_KEY));
  const [fontSize, setFontSize] = createSignal(initialFont >= MIN_FONT && initialFont <= MAX_FONT ? initialFont : terminalFont.size);
  const [full, setFull] = createSignal(false);
  const [pasteText, setPasteText] = createSignal<string | null>(null);
  const [error, setError] = createSignal<string | null>(null);
  const [message, setMessage] = createSignal<string | null>(null);
  const [hasSelection, setHasSelection] = createSignal(false);
  // The Linux user of the shell. Kept with the server id: another server starts as root again.
  const [picked, setPicked] = createSignal({ id: id(), name: "root" });
  const user = () => (picked().id === id() ? picked().name : "root");
  const [users, setUsers] = createSignal<string[]>(["root"]);
  // null: the "New user" window is closed.
  const [newUser, setNewUser] = createSignal<string | null>(null);
  const [newUserError, setNewUserError] = createSignal<string | null>(null);
  const [creating, setCreating] = createSignal(false);
  const theme = () => (light() ? lightTerminalTheme : terminalTheme);
  const focus = () => terminal()?.focus();

  // The server name for the page path; the terminal itself does not need it.
  const [hostname, setHostname] = createSignal<string | null>(null);
  createEffect(() => {
    const current = id();
    let active = true;
    void portalFetch(`/api/instances/${current}`)
      .then((response) => (response.ok ? response.json() : null))
      .then((payload) => {
        if (active && payload?.instance?.hostname) setHostname(String(payload.instance.hostname));
      })
      .catch(() => undefined);
    onCleanup(() => {
      active = false;
    });
  });

  createEffect(() => {
    const current = terminal();
    const look = theme();
    const size = fontSize();
    if (!current) return;
    current.options.theme = look;
    current.options.fontSize = size;
    resizeTerminal?.();
  });

  // Leaving the browser's full screen (Esc) also leaves ours.
  onMount(() => {
    const onChange = () => {
      if (!document.fullscreenElement) setFull(false);
    };
    document.addEventListener("fullscreenchange", onChange);
    onCleanup(() => {
      document.removeEventListener("fullscreenchange", onChange);
      if (document.fullscreenElement) void document.exitFullscreen().catch(() => undefined);
    });
  });

  const toggleFull = () => {
    const next = !full();
    setFull(next);
    // The whole document goes full screen so menus, toasts and the paste window stay visible.
    // Where the browser has no full screen (iPhone), the CSS layout alone fills the window.
    if (next) void document.documentElement.requestFullscreen?.().catch(() => undefined);
    else if (document.fullscreenElement) void document.exitFullscreen().catch(() => undefined);
    requestAnimationFrame(focus);
  };

  const toggleLight = () => {
    remember(LIGHT_KEY, light() ? "0" : "1");
    setLight(!light());
    focus();
  };

  const changeFont = (step: number) => {
    const size = Math.min(MAX_FONT, Math.max(MIN_FONT, fontSize() + step));
    remember(FONT_KEY, String(size));
    setFontSize(size);
  };

  const copy = async (text: string, done: string) => {
    try {
      await copyText(text);
      setMessage(done);
    } catch {
      setError(ui().copyFailed);
    }
    focus();
  };

  const copySelection = () => {
    const text = terminal()?.getSelection();
    if (text) void copy(text, ui().selectionCopied);
  };

  const copyAll = () => {
    const current = terminal();
    if (current) void copy(bufferText(current.buffer.active), ui().copied);
  };

  // Pasting runs commands, so show what will be sent first.
  const askPaste = async () => {
    try {
      const text = await navigator.clipboard.readText();
      if (text) setPasteText(text);
      else focus();
    } catch {
      setError(ui().pasteFailed);
    }
  };

  const confirmPaste = () => {
    const text = pasteText();
    setPasteText(null);
    if (text) terminal()?.paste(text);
    requestAnimationFrame(focus);
  };

  const stamp = () => new Date().toISOString().slice(0, 19).replace(/[T:]/g, "-");

  const screenshot = async () => {
    const current = terminal();
    if (!current) return;
    try {
      const blob = await screenshotPng(current.buffer.active, current.cols, current.rows, theme(), fontSize());
      downloadBlob(blob, `terminal-${id().slice(0, 8)}-${stamp()}.png`);
      setMessage(ui().screenshotSaved);
    } catch (err) {
      setError(err instanceof Error ? err.message : say("Action failed"));
    }
    current.focus();
  };

  const download = () => {
    const current = terminal();
    if (!current) return;
    const blob = new Blob([`${bufferText(current.buffer.active)}\n`], { type: "text/plain" });
    downloadBlob(blob, `terminal-${id().slice(0, 8)}-${stamp()}.txt`);
  };

  const reconnect = () => {
    setError(null);
    setConnection("connecting");
    setSession((value) => value + 1);
  };

  const loadUsers = async () => {
    const response = await portalFetch(`/api/instances/${id()}/linux-users`);
    if (!response.ok) throw new Error(say("Unable to load the users"));
    const payload = (await response.json()) as { users: { name: string }[] };
    setUsers(payload.users.map((entry) => entry.name));
  };

  createEffect(
    on(id, () => {
      setUsers(["root"]);
      // Quietly: opening the menu tries again and reports a failure.
      void loadUsers().catch(() => undefined);
    }),
  );

  const switchUser = (name: string) => {
    if (name === user()) return;
    setPicked({ id: id(), name });
    reconnect();
  };

  const closeNewUser = () => {
    setNewUser(null);
    setNewUserError(null);
  };

  const createUser = async () => {
    const name = newUser() ?? "";
    if (creating()) return;
    if (!LINUX_USER.test(name)) {
      setNewUserError(ui().usernameInvalid);
      return;
    }
    setCreating(true);
    setNewUserError(null);
    try {
      const response = await portalFetch(`/api/instances/${id()}/linux-users`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ name }),
      });
      const payload = await response.json().catch(() => null);
      if (!response.ok) throw new Error(payload?.error || ui().userCreateFailed);
      setUsers((list) => (list.includes(name) ? list : [...list, name]));
      closeNewUser();
      setMessage(ui().userCreated.replace("{name}", name));
      switchUser(name);
    } catch (err) {
      setNewUserError(err instanceof Error ? err.message : ui().userCreateFailed);
    } finally {
      setCreating(false);
    }
  };

  // One terminal session per (server, reconnect count, Linux user). The look is read untracked,
  // so changing it never reconnects.
  createEffect(
    on([id, session, user], ([serverId, , shellUser]) => {
      let disposed = false;
      let cleanup = () => {};
      // A new session gets a new element: xterm.js builds inside it.
      const host = document.createElement("div");
      host.className = "yts-terminal";
      host.setAttribute("aria-label", "Instance terminal");
      hostRef?.replaceChildren(host);
      void (async () => {
        try {
          const response = await portalFetch(`/api/instances/${serverId}/terminal-ticket`, {
            method: "POST",
            headers: { "content-type": "application/json" },
            body: JSON.stringify(shellUser === "root" ? {} : { user: shellUser }),
          });
          const payload = await response.json();
          if (!response.ok) throw new Error(sayServer(payload.error) || say("Action failed"));
          const [{ Terminal }, { FitAddon }] = await Promise.all([import("@xterm/xterm"), import("@xterm/addon-fit")]);
          if (disposed) return;
          const term = new Terminal({
            cursorBlink: true,
            convertEol: true,
            scrollback: 5000,
            fontFamily: terminalFont.family,
            fontSize: fontSize(),
            lineHeight: terminalFont.lineHeight,
            theme: theme(),
          });
          const fit = new FitAddon();
          term.loadAddon(fit);
          term.open(host);
          fit.fit();
          setTerminal(term);
          term.focus();
          const protocol = window.location.protocol === "https:" ? "wss:" : "ws:";
          const socket = new WebSocket(`${protocol}//${window.location.host}/terminal-ws`, payload.ticket);
          const send = (value: Record<string, unknown>) => {
            if (socket.readyState === WebSocket.OPEN) socket.send(JSON.stringify(value));
          };
          const resize = () => {
            fit.fit();
            send({ type: "resize", cols: term.cols, rows: term.rows });
          };
          socket.addEventListener("open", () => {
            setConnection("connected");
            resize();
          });
          socket.addEventListener("message", (event) => {
            try {
              const message = JSON.parse(String(event.data));
              if (message.type === "output") term.write(message.data);
            } catch {}
          });
          socket.addEventListener("close", (event) => {
            if (disposed) return;
            setConnection("disconnected");
            term.write(`\r\n\x1b[90m${ui()[sessionEndText(event.reason)]}\x1b[0m\r\n`);
          });
          socket.addEventListener("error", () => {
            if (!disposed) setError(say("The terminal connection failed."));
          });
          // The server limits message size and speed, so a large paste goes out in pieces, in order.
          let queue = Promise.resolve();
          let waiting = 0;
          const input = term.onData((data) => {
            const chunks = inputChunks(data);
            if (chunks.length === 1 && !waiting) {
              send({ type: "input", data });
              return;
            }
            waiting += 1;
            queue = queue.then(async () => {
              for (const chunk of chunks) {
                if (disposed) break;
                send({ type: "input", data: chunk });
                if (chunks.length > 1) await new Promise((resolve) => setTimeout(resolve, 100));
              }
              waiting -= 1;
            });
          });
          const selection = term.onSelectionChange(() => setHasSelection(term.hasSelection()));
          resizeTerminal = resize;
          const observer = new ResizeObserver(resize);
          observer.observe(host);
          cleanup = () => {
            observer.disconnect();
            input.dispose();
            selection.dispose();
            setHasSelection(false);
            resizeTerminal = null;
            setTerminal(null);
            term.dispose();
            socket.close();
          };
        } catch (err) {
          if (disposed) return;
          setError(err instanceof Error ? err.message : say("Action failed"));
          setConnection("unavailable");
        }
      })();
      onCleanup(() => {
        disposed = true;
        cleanup();
      });
    }),
  );

  const status = () =>
    ({
      connecting: { tone: "info" as const, label: ui().connecting },
      connected: { tone: "positive" as const, label: ui().connected },
      disconnected: { tone: "neutral" as const, label: ui().disconnected },
      unavailable: { tone: "negative" as const, label: ui().unavailable },
    })[connection()];
  const pasteLines = () => {
    const text = pasteText();
    return text ? text.replace(/\n$/, "").split("\n").length : 0;
  };
  const userList = () => (users().includes(user()) ? users() : [...users(), user()]);

  return (
        <div class={full() ? "kd-terminal-page kd-terminal-page--full" : "kd-terminal-page"}>
          <PageHeader
            back={
              <PageBreadcrumb
                trail={[
                  { label: dashboardCopy().instances, to: "/dashboard/instances" },
                  { label: hostname() || "…", to: `/dashboard/instances/${id()}` },
                  { label: ui().webTerminal },
                ]}
              />
            }
            title={
              <span class="kd-terminal-title">
                <span class="cds--visually-hidden">{ui().webTerminal}</span>
                <StatusDot tone={status().tone}>{status().label}</StatusDot>
              </span>
            }
            actions={
              <div class="kd-terminal-tools">
                <OverflowMenu data-kh-notrack
                  size="sm"
                  class="kd-terminal-user"
                  label={ui().switchUser}
                  onOpen={() => void loadUsers().catch(() => setError(ui().usersFailed))}
                  trigger={
                    <span class="kd-terminal-user__label">
                      <Icon icon={UserAvatar16} />
                      <span>{user()}</span>
                      <Icon icon={ChevronDown16} />
                    </span>
                  }
                  items={[
                    ...userList().map((name) => ({
                      text: (
                        <span class="kd-terminal-user__item">
                          {name}
                          <Show when={name === user()}>
                            <Icon icon={Checkmark16} />
                          </Show>
                        </span>
                      ),
                      current: name === user(),
                      onSelect: () => switchUser(name),
                    })),
                    { text: ui().newUser, divider: true, onSelect: () => setNewUser("") },
                  ]}
                />
                <ToolButton data-kh-notrack label={light() ? ui().darkTerminal : ui().lightTerminal} icon={light() ? Asleep16 : Light16} onClick={toggleLight} />
                <ToolButton data-kh-notrack label={hasSelection() ? ui().copySelection : ui().selectionEmpty} icon={TextSelection16} off={!hasSelection()} onClick={copySelection} />
                <ToolButton data-kh-notrack label={ui().copyOutput} icon={Copy16} onClick={copyAll} />
                <ToolButton data-kh-notrack label={ui().paste} icon={Paste16} onClick={() => void askPaste()} />
                <ToolButton data-kh-notrack label={ui().screenshot} icon={Camera16} onClick={() => void screenshot()} />
                <ToolButton data-kh-notrack label={full() ? ui().exitFullScreen : ui().fullScreen} icon={full() ? Minimize16 : Maximize16} onClick={toggleFull} />
                <OverflowMenu data-kh-notrack
                  size="sm"
                  label={ui().more}
                  trigger={<Icon icon={OverflowMenuVertical16} class="cds--overflow-menu__icon" />}
                  items={[
                    { text: ui().clearScreen, onSelect: () => terminal()?.clear() },
                    { text: ui().resetTerminal, onSelect: () => terminal()?.reset() },
                    { text: `${ui().largerFont} (${fontSize()}px)`, disabled: fontSize() >= MAX_FONT, onSelect: () => changeFont(1) },
                    { text: ui().smallerFont, disabled: fontSize() <= MIN_FONT, onSelect: () => changeFont(-1) },
                    { text: ui().downloadOutput, onSelect: download },
                  ]}
                />
                <Button data-kh-notrack kind="tertiary" size="sm" icon={Renew16} onClick={reconnect} title={ui().reconnectHint}>
                  {ui().reconnect}
                </Button>
              </div>
            }
          />
          <FeedbackToasts message={message()} error={error()} onClearMessage={() => setMessage(null)} onClearError={() => setError(null)} />
          <div class="kd-terminal" style={{ background: theme().background }}>
            <div ref={hostRef} style={{ display: "contents" }} />
          </div>
          <Show when={newUser() !== null}>
            <Modal data-kh-notrack
              size="xs"
              heading={ui().newUserTitle}
              primaryText={ui().createUser}
              secondaryText={ui().cancel}
              primaryDisabled={creating() || !LINUX_USER.test(newUser() ?? "")}
              onClose={closeNewUser}
              onPrimary={() => void createUser()}
            >
              <form
                onSubmit={(event) => {
                  event.preventDefault();
                  void createUser();
                }}
              >
                <TextInput
                  id="kd-new-linux-user"
                  label={ui().username}
                  value={newUser() ?? ""}
                  maxLength={32}
                  autocomplete="off"
                  autocapitalize="none"
                  spellcheck={false}
                  autofocus
                  invalid={Boolean(newUserError()) || Boolean(newUser() && !LINUX_USER.test(newUser()!))}
                  invalidText={newUserError() || ui().usernameInvalid}
                  onValue={(value) => {
                    setNewUser(value);
                    setNewUserError(null);
                  }}
                />
              </form>
            </Modal>
          </Show>
          <Show when={pasteText() !== null}>
            <Modal data-kh-notrack heading={ui().pasteTitle} primaryText={ui().paste} secondaryText={ui().cancel} onClose={() => setPasteText(null)} onPrimary={confirmPaste}>
              <p>{ui().pasteWarning}</p>
              <Show when={pasteLines() > 1}>
                <p class="kd-terminal-paste-lines">{ui().pasteLines.replace("{count}", String(pasteLines()))}</p>
              </Show>
              <pre class="kd-terminal-paste-preview">{pasteText()?.slice(0, 2000)}</pre>
            </Modal>
          </Show>
        </div>
  );
}
