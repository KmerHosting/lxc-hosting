import { currentLxcCopy } from "@/i18n";
import { dash } from "@/lib/app-urls";
import { onMount } from "solid-js";
import { useSearchParams } from "@solidjs/router";
import { signInUrl } from "@/components/BalanceDialog";
import { safeInternalPath } from "@/pages/login";
import { setHead } from "@/lib/head";

const CENTRAL_REGISTER_URL = dash("/register");

// Accounts are created on the central KmerHosting account.
export default function RegisterRedirect() {
  setHead(() => ({
    meta: [
      { title: `${currentLxcCopy().createAccount} — KmerHosting` },
      { name: "robots", content: "noindex" },
    ],
  }));
  const [search] = useSearchParams();
  const url = typeof search.return_to === "string" ? signInUrl(safeInternalPath(search.return_to), "register") : CENTRAL_REGISTER_URL;
  onMount(() => window.location.replace(url));
  return null;
}
