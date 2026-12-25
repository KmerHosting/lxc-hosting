const notConfirmed: Record<string, string> = {
  en: "The server could not confirm the sign-out. Your session may still be active: close your browser or try again.",
  fr: "La déconnexion n'a pas pu être confirmée par le serveur. Votre session peut rester active : fermez votre navigateur ou réessayez.",
  "zh-Hans": "服务器无法确认您已退出登录。您的会话可能仍然有效：请关闭浏览器或重试。",
  "zh-Hant": "伺服器無法確認您已登出。您的工作階段可能仍然有效：請關閉瀏覽器或再試一次。",
};

// Ends the session on the server, then goes to the home page. When the server call fails the
// session cookie may still be valid, so say that instead of silently looking signed out.
export async function signOut() {
  let ok = false;
  try {
    const response = await fetch("/api/auth/logout", { method: "POST" });
    ok = response.ok;
  } catch {
    ok = false;
  }
  if (!ok && typeof window !== "undefined") {
    const lang = document.documentElement.lang;
    window.alert(notConfirmed[lang] ?? (lang.toLowerCase().startsWith("fr") ? notConfirmed.fr : notConfirmed.en));
  }
  window.location.href = "/";
}
