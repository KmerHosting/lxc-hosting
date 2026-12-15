import { For, Show, createMemo, createSignal, onCleanup, onMount } from "solid-js";

// A small SVG line chart for the instance metrics: horizontal grid lines, a time axis, a value
// axis and a hover read-out. It replaces recharts' LineChart / ResponsiveContainer, which only
// exist for React; it fills its container (.kd-chart sets the height).

export type ChartSeries = { key: string; name: string; color: string; step?: boolean };
export type ChartRow = { time: string } & Record<string, number | string>;

export function LineChart(props: {
  data: ChartRow[];
  series: ChartSeries[];
  /** Fixed value range; the default runs from 0 to the largest value. */
  domain?: [number, number];
  unit?: string;
  format?: (value: number) => string;
  yWidth?: number;
}) {
  let box: HTMLDivElement | undefined;
  const [size, setSize] = createSignal({ width: 0, height: 0 });
  const [hover, setHover] = createSignal<number | null>(null);
  onMount(() => {
    if (!box) return;
    const measure = () => setSize({ width: box!.clientWidth, height: box!.clientHeight });
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(box);
    onCleanup(() => observer.disconnect());
  });

  const pad = { top: 8, right: 8, bottom: 24 };
  const left = () => props.yWidth ?? 42;
  const label = (value: number) => (props.format ? props.format(value) : `${Number(value.toFixed(2))}${props.unit ?? ""}`);
  const range = createMemo<[number, number]>(() => {
    if (props.domain) return props.domain;
    let max = 0;
    for (const row of props.data) for (const series of props.series) max = Math.max(max, Number(row[series.key]) || 0);
    return [0, max > 0 ? niceCeil(max) : 1];
  });
  const plotWidth = () => Math.max(1, size().width - left() - pad.right);
  const plotHeight = () => Math.max(1, size().height - pad.top - pad.bottom);
  const x = (index: number) => left() + (props.data.length > 1 ? (index / (props.data.length - 1)) * plotWidth() : plotWidth() / 2);
  const y = (value: number) => {
    const [min, max] = range();
    return pad.top + plotHeight() - ((value - min) / (max - min || 1)) * plotHeight();
  };
  const ticks = createMemo(() => {
    const [min, max] = range();
    return Array.from({ length: 5 }, (_, index) => min + ((max - min) * index) / 4);
  });
  // Time labels at least 45 px apart (recharts' minTickGap).
  const xTicks = createMemo(() => {
    const out: number[] = [];
    let last = -Infinity;
    props.data.forEach((_, index) => {
      if (x(index) - last >= 45 + 40) {
        out.push(index);
        last = x(index);
      }
    });
    return out;
  });
  const path = (series: ChartSeries) =>
    props.data
      .map((row, index) => {
        const px = x(index);
        const py = y(Number(row[series.key]) || 0);
        if (index === 0) return `M${px},${py}`;
        return series.step ? `H${px}V${py}` : `L${px},${py}`;
      })
      .join("");

  const onMove = (event: MouseEvent) => {
    if (!box || props.data.length === 0) return;
    const bounds = box.getBoundingClientRect();
    const offset = event.clientX - bounds.left - left();
    const index = props.data.length > 1 ? Math.round((offset / plotWidth()) * (props.data.length - 1)) : 0;
    setHover(Math.min(props.data.length - 1, Math.max(0, index)));
  };

  return (
    <div ref={box} class="kd-linechart" onMouseMove={onMove} onMouseLeave={() => setHover(null)}>
      <Show when={size().width > 0}>
        <svg width={size().width} height={size().height} role="img">
          <For each={ticks()}>
            {(tick) => (
              <>
                <line class="kd-linechart__grid" x1={left()} x2={left() + plotWidth()} y1={y(tick)} y2={y(tick)} />
                <text class="kd-linechart__tick" x={left() - 6} y={y(tick)} text-anchor="end" dominant-baseline="middle">
                  {label(tick)}
                </text>
              </>
            )}
          </For>
          <For each={xTicks()}>
            {(index) => (
              <text class="kd-linechart__tick" x={x(index)} y={size().height - 6} text-anchor="middle">
                {props.data[index]?.time}
              </text>
            )}
          </For>
          <For each={props.series}>{(series) => <path d={path(series)} fill="none" stroke={series.color} stroke-width="2" />}</For>
          <Show when={hover() !== null}>
            <line class="kd-linechart__cursor" x1={x(hover()!)} x2={x(hover()!)} y1={pad.top} y2={pad.top + plotHeight()} />
          </Show>
        </svg>
        <Show when={hover() !== null && props.data[hover()!]}>
          {(row) => (
            <div class="kd-linechart__tooltip" style={{ left: `${Math.min(x(hover()!) + 12, size().width - 160)}px` }}>
              <p class="kd-linechart__tooltip-time">{row().time}</p>
              <For each={props.series}>
                {(series) => (
                  <p style={{ color: series.color }}>
                    {series.name} : {label(Number(row()[series.key]) || 0)}
                  </p>
                )}
              </For>
            </div>
          )}
        </Show>
      </Show>
    </div>
  );
}

function niceCeil(value: number) {
  const power = 10 ** Math.floor(Math.log10(value));
  const step = [1, 2, 2.5, 5, 10].find((candidate) => candidate * power >= value) ?? 10;
  return step * power;
}
