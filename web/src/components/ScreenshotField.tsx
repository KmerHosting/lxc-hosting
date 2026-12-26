import { For, Show, createSignal } from "solid-js";
import { InlineLoading, InlineNotification } from "@/components/ui/carbon";
import { Icon } from "@/components/ui/icon";
import { SCREENSHOT_COUNT, ScreenshotError, isSameScreenshot, prepareScreenshot, type Screenshot } from "@/lib/screenshots";
import { fillHosts } from "@/lxc-hosts-i18n";
import { currentFreeVpsCopy, type FreeVpsCopy } from "@/lxc-free-vps-i18n";
import Close16 from "@carbon/icons/es/close/16";
import Upload16 from "@carbon/icons/es/upload/16";

type Refusal = { key: "shotsSame" | "shotsMany" | "shotType" | "shotTooLarge"; name: string };

/** One field for the 5 screenshots: drop or choose, small pictures with a remove button, "3 of 5". */
export function ScreenshotField(props: {
  shots: Screenshot[];
  onChange: (update: (list: Screenshot[]) => Screenshot[]) => void;
  preparing: boolean;
  onPreparing: (preparing: boolean) => void;
  disabled?: boolean;
}) {
  const copy = (): FreeVpsCopy => currentFreeVpsCopy();
  const [dragOver, setDragOver] = createSignal(false);
  // Read in the JSX, so the message follows the page language.
  const [refusals, setRefusals] = createSignal<Refusal[]>([]);
  let input: HTMLInputElement | undefined;
  const locked = () => props.disabled || props.preparing;
  const full = () => props.shots.length >= SCREENSHOT_COUNT;

  async function add(files: FileList | null | undefined) {
    const chosen = Array.from(files ?? []);
    if (!chosen.length || locked()) return;
    setRefusals([]);
    props.onPreparing(true);
    const refuse = (key: Refusal["key"], name: string) => setRefusals((list) => [...list, { key, name }]);
    for (const file of chosen) {
      if (full()) {
        refuse("shotsMany", file.name);
        break;
      }
      try {
        const shot = await prepareScreenshot(file);
        if (props.shots.some((item) => isSameScreenshot(item, shot))) {
          URL.revokeObjectURL(shot.url);
          refuse("shotsSame", file.name);
        } else props.onChange((list) => [...list, shot]);
      } catch (error) {
        refuse(error instanceof ScreenshotError && error.problem === "size" ? "shotTooLarge" : "shotType", file.name);
      }
    }
    props.onPreparing(false);
  }

  function remove(shot: Screenshot) {
    URL.revokeObjectURL(shot.url);
    setRefusals([]);
    props.onChange((list) => list.filter((item) => item !== shot));
    // The button that was pressed is gone: keep the keyboard in the field.
    document.getElementById("free-vps-shots")?.focus();
  }

  return (
    <div class="kd-shots">
      <input
        ref={(element) => (input = element)}
        type="file"
        multiple
        hidden
        accept="image/png,image/jpeg,image/webp"
        onChange={(event) => {
          void add(event.currentTarget.files);
          event.currentTarget.value = "";
        }}
      />
      <button
        id="free-vps-shots"
        type="button"
        class="kd-shots__drop"
        classList={{ "is-over": dragOver() }}
        aria-describedby="free-vps-shots-count"
        aria-disabled={locked() || full() || undefined}
        onClick={() => !locked() && !full() && input?.click()}
        onDragOver={(event) => {
          event.preventDefault();
          setDragOver(true);
        }}
        onDragLeave={() => setDragOver(false)}
        onDrop={(event) => {
          event.preventDefault();
          setDragOver(false);
          void add(event.dataTransfer?.files);
        }}
      >
        <Icon icon={Upload16} />
        <span>{copy().shotsDrop}</span>
      </button>
      <div class="kd-shots__state" role="status">
        <span id="free-vps-shots-count">{fillHosts(copy().shotsCount, { n: props.shots.length })}</span>
        <Show when={props.preparing}>
          <InlineLoading description={copy().shotsPreparing} />
        </Show>
      </div>
      <Show when={props.shots.length}>
        <ul class="kd-shots__list">
          <For each={props.shots}>
            {(shot, index) => (
              <li>
                <img src={shot.url} alt={fillHosts(copy().shotAlt, { n: index() + 1 })} />
                <button type="button" class="kd-shots__remove" disabled={props.disabled} aria-label={fillHosts(copy().shotRemove, { n: index() + 1 })} title={fillHosts(copy().shotRemove, { n: index() + 1 })} onClick={() => remove(shot)}>
                  <Icon icon={Close16} />
                </button>
              </li>
            )}
          </For>
        </ul>
      </Show>
      <For each={refusals()}>{(refusal) => <InlineNotification kind="error" lowContrast hideCloseButton role="alert" title={fillHosts(copy()[refusal.key], { name: refusal.name })} />}</For>
    </div>
  );
}
