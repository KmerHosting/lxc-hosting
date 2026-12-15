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
    const fr = document.documentElement.lang.toLowerCase().startsWith("fr");
    window.alert(
      fr
        ? "La déconnexion n'a pas pu être confirmée par le serveur. Votre session peut rester active : fermez votre navigateur ou réessayez."
        : "The server could not confirm the sign-out. Your session may still be active: close your browser or try again.",
    );
  }
  window.location.href = "/";
}
