import { For, type JSX } from "solid-js";
import { Dynamic } from "solid-js/web";

// Renders a Carbon icon descriptor from @carbon/icons (the same artwork @carbon/react/icons used),
// so the port keeps Carbon's icons without a React wrapper.
export type IconNode = { elem: string; attrs: Record<string, string | number>; content?: IconNode[] };
export type IconDescriptor = IconNode & { name?: string; size?: number };

function Node(props: { node: IconNode }) {
  return (
    <Dynamic component={props.node.elem} {...props.node.attrs}>
      <For each={props.node.content ?? []}>{(child) => <Node node={child} />}</For>
    </Dynamic>
  );
}

export function Icon(props: { icon: IconDescriptor; size?: number; class?: string; label?: string; style?: JSX.CSSProperties }) {
  const size = () => props.size ?? props.icon.size ?? 16;
  return (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      viewBox={String(props.icon.attrs.viewBox ?? "0 0 32 32")}
      fill="currentColor"
      width={size()}
      height={size()}
      class={props.class}
      style={props.style}
      aria-hidden={props.label ? undefined : "true"}
      aria-label={props.label}
      role={props.label ? "img" : undefined}
      preserveAspectRatio="xMidYMid meet"
    >
      <For each={props.icon.content ?? []}>{(child) => <Node node={child} />}</For>
    </svg>
  );
}
