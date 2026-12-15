import { dash } from "@/lib/app-urls";
import { onMount } from "solid-js";
import { setHead } from "@/lib/head";

const CENTRAL_REGISTER_URL = dash("/register");

// Accounts are created on the central KmerHosting account.
export default function RegisterRedirect() {
  setHead({
    meta: [
      { title: "Create Account — KmerHosting" },
      { name: "description", content: "Create your central KmerHosting account." },
      { name: "robots", content: "noindex" },
    ],
  });
  onMount(() => window.location.replace(CENTRAL_REGISTER_URL));
  return null;
}
