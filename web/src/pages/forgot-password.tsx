import { AuthHandoff } from "@/components/site/AuthHandoff";
import { currentMiscCopy } from "@/lxc-misc-i18n";
import { setHead } from "@/lib/head";
export default function ForgotPassword() {
  setHead({
    meta: [
      { title: "Password Recovery — VPS Hosting (LXC)" },
      { name: "description", content: "Recover your central KmerHosting account password." },
      { name: "robots", content: "noindex" },
    ],
  });
  const t = () => currentMiscCopy();
  return (
    <AuthHandoff
      title={t().recoverTitle}
      lead={t().recoverLead}
      action={{ href: "https://dash.kmerhosting.com/forgot-password/", label: t().recoverAction }}
    />
  );
}
