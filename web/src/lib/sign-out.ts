import { say } from "@/portal-text";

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
    window.alert(say("The server could not confirm the sign-out. Your session may still be active: close your browser or try again."));
  }
  window.location.href = "/";
}
