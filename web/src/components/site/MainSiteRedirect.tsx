import { onMount } from "solid-js";
import { websiteUrl } from "@/lib/website-url";
import { setHead } from "@/lib/head";
import { locale } from "@/locale";

/** Company and legal pages live on the main website, translated in every language. */
export function MainSiteRedirect(props: { path: string }) {
  setHead({ meta: [{ title: "KmerHosting" }, { name: "robots", content: "noindex" }], links: [{ rel: "canonical", href: websiteUrl(props.path, "en") }] });
  onMount(() => window.location.replace(websiteUrl(props.path, locale())));
  return null;
}
