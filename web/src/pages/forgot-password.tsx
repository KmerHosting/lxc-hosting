import { say } from "@/portal-text";
import { dash } from "@/lib/app-urls";
import { AuthHandoff } from "@/components/site/AuthHandoff";
import { currentMiscCopy } from "@/lxc-misc-i18n";
import { setHead } from "@/lib/head";
export default function ForgotPassword() {
  setHead(() => ({
    meta: [
      { title: `${currentMiscCopy().recoverTitle} — VPS Hosting (LXC)` },
      { name: "robots", content: "noindex" },
    ],
  }));
  const t = () => currentMiscCopy();
  return (
    <AuthHandoff
      title={t().recoverTitle}
      lead={t().recoverLead}
      action={{ href: dash("/forgot-password/"), label: t().recoverAction }}
    />
  );
}
