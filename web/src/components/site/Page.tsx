import { Show, type JSX } from "solid-js";
import { Column, Grid, Theme } from "@/components/ui/carbon";
import { MAIN_CONTENT_ID } from "./SiteChrome";

// Building blocks of the public pages (white Carbon theme zone, hero, bands, prose).
export function CarbonPage(props: { children: JSX.Element }) {
  return (
    <Theme theme="white" class="kh-carbon">
      <main id={MAIN_CONTENT_ID}>{props.children}</main>
    </Theme>
  );
}

export function PageHero(props: { title: JSX.Element; lead?: JSX.Element; children?: JSX.Element }) {
  return (
    <section class="kh-page-hero">
      <Grid>
        <Column sm={4} md={8} lg={10}>
          <h1>{props.title}</h1>
          <Show when={props.lead}>
            <p class="kh-page-hero__lead">{props.lead}</p>
          </Show>
          {props.children}
        </Column>
      </Grid>
    </section>
  );
}

export function PageSection(props: { children: JSX.Element; layer?: boolean; narrow?: boolean }) {
  return (
    <section class={props.layer ? "kh-band kh-band--layer" : "kh-band"}>
      <Grid>
        <Column sm={4} md={8} lg={props.narrow ? 10 : 16}>
          {props.children}
        </Column>
      </Grid>
    </section>
  );
}

export function Prose(props: { children: JSX.Element }) {
  return <div class="kh-prose">{props.children}</div>;
}
