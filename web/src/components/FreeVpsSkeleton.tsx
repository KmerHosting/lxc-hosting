import { Index } from "solid-js";
import { SkeletonText } from "@/components/ui/carbon";

/** Two server cards, while the server list loads. */
export function HostTilesSkeleton() {
  return (
    <div class="kd-host-grid" aria-hidden="true">
      <Index each={[0, 1]}>{() => <div class="cds--skeleton__placeholder kd-skeleton-tile" />}</Index>
    </div>
  );
}

/** The three steps of the Free VPS form, while the account's request and servers load. */
export function FreeVpsSkeleton() {
  return (
    <div class="kd-stack" aria-busy="true">
      <section class="kd-panel">
        <SkeletonText heading width="45%" />
        <SkeletonText width="90%" />
        <div class="cds--skeleton__placeholder kd-skeleton-field kd-skeleton-field--short" />
        <div class="cds--skeleton__placeholder kd-skeleton-area" />
        <div class="cds--skeleton__placeholder kd-skeleton-button" />
      </section>
      <section class="kd-panel">
        <SkeletonText heading width="38%" />
        <div class="cds--skeleton__placeholder kd-skeleton-area" />
        <SkeletonText width="30%" />
      </section>
      <section class="kd-panel">
        <SkeletonText heading width="28%" />
        <SkeletonText width="60%" />
        <HostTilesSkeleton />
        <div class="cds--skeleton__placeholder kd-skeleton-field" />
        <div class="cds--skeleton__placeholder kd-skeleton-button" />
      </section>
    </div>
  );
}
