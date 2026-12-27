import { say } from "@/portal-text";
import { dash } from "@/lib/app-urls";
import { AuthHandoff } from "@/components/site/AuthHandoff";
import { currentMiscCopy } from "@/lxc-misc-i18n";
import { setHead } from "@/lib/head";
export default function ResetPassword() {
  setHead(() => ({
    meta: [
      { title: `${currentMiscCopy().resetTitle} — VPS Hosting (LXC)` },
      { name: "robots", content: "noindex" },
    ],
  }));
  const t = () => currentMiscCopy();
  return (
    <AuthHandoff
      title={t().resetTitle}
      lead={t().resetLead}
      action={{ href: dash("/forgot-password/"), label: t().resetAction }}
    />
  );
}
