//! What a member of somebody else's account may do in the portal: which permission each API route
//! needs. Same permissions as the dash (functions/_shared/member-access.ts in kmerhosting-supabase).
//!
//! A route that is not listed is closed to members, so a new route stays closed until somebody
//! decides here. These stay with the account's owner on purpose: billing address, Free VPS requests,
//! free offers, Instant Deploy, and the signed administrator and gateway routes.

pub const VIEW: &str = "services.view";
pub const MANAGE: &str = "services.manage";
pub const ACCESS: &str = "services.access";
pub const DELETE: &str = "services.delete";
pub const BILLING: &str = "billing.view";
pub const SPEND: &str = "billing.spend";

/// One API request, reduced to what the rules read.
#[derive(Debug, Clone, Copy, Default)]
pub struct Call<'a> {
    pub method: &'a str,
    /// The raw path, as the router matches it.
    pub path: &'a str,
    /// `?credentials=` on the apps list: the app passwords, read from the server.
    pub credentials: bool,
    /// `action` of the JSON body.
    pub action: Option<&'a str>,
    /// `freeGrant: true` in the JSON body: an order that uses a free offer of the owner.
    pub free_grant: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// Answers the same to everybody, or handles members itself.
    Open,
    /// A read.
    Read(&'static str),
    /// A change, with the words the owner reads in the history.
    Write(&'static str, &'static str),
    /// Only the owner.
    Closed,
}

pub fn rule(call: Call) -> Rule {
    use Rule::{Closed, Open, Read, Write};
    let path: Vec<&str> = call.path.split('/').skip(1).collect();
    let method = if call.method == "HEAD" { "GET" } else { call.method };
    match (method, path.as_slice()) {
        ("OPTIONS", _) => Open,
        // Sign-in, sign-out and who is signed in (/api/auth/me reads the membership itself).
        (_, ["api", "auth", ..]) => Open,
        // The language of a member is their own: the handler leaves the owner's alone.
        ("PATCH", ["api", "profile", "language"]) => Open,
        ("GET", ["api", "hosts"]) | ("GET" | "POST", ["api", "domains", "check"]) | ("POST", ["api", "ops-report"]) => Open,

        ("GET", ["api", "profile"]) => Read(VIEW),
        ("GET", ["api", "billing"]) | ("GET", ["api", "billing", "documents", _, "download"]) | ("GET", ["api", "history"]) => Read(BILLING),
        ("GET" | "POST", ["api", "promo"]) | ("GET", ["api", "custom-offers", _]) => Read(SPEND),
        ("POST", ["api", "orders"]) if !call.free_grant => Write(SPEND, "server order"),

        ("GET", ["api", "instances"]) => Read(VIEW),
        (_, ["api", "instances", _, rest @ ..]) => instance(method, rest, call),

        ("GET", ["api", "databases"]) => Read(VIEW),
        ("POST", ["api", "databases"]) => Write(SPEND, "database order"),
        ("GET", ["api", "databases", _]) => Read(VIEW),
        ("POST", ["api", "databases", _]) => match call.action {
            Some("start") => Write(MANAGE, "database start"),
            Some("stop") => Write(MANAGE, "database stop"),
            Some("restart") => Write(MANAGE, "database restart"),
            Some("backup") => Write(MANAGE, "database backup"),
            Some("access") => Write(ACCESS, "database access list"),
            Some("reset-password") => Write(ACCESS, "database password change"),
            Some("restore") => Write(DELETE, "database restore"),
            _ => Closed,
        },
        // The whole content of the database.
        ("GET", ["api", "databases", _, "backups", _]) => Write(ACCESS, "database backup download"),
        _ => Closed,
    }
}

/// `/api/instances/{id}` and below.
fn instance(method: &str, rest: &[&str], call: Call) -> Rule {
    use Rule::{Closed, Read, Write};
    match (method, rest) {
        ("GET", [] | ["events" | "metrics" | "snapshots" | "domains"]) => Read(VIEW),
        ("POST", ["actions"]) => match call.action {
            Some("start") => Write(MANAGE, "server start"),
            Some("restart") => Write(MANAGE, "server restart"),
            Some("freeze") => Write(MANAGE, "server freeze"),
            Some("stop") => Write(MANAGE, "server stop"),
            _ => Closed,
        },
        ("POST", ["snapshots"]) => Write(MANAGE, "snapshot creation"),
        ("PUT", ["snapshots"]) => Write(DELETE, "snapshot restore"),
        ("DELETE", ["snapshots"]) => Write(DELETE, "snapshot deletion"),
        ("GET", ["backups"]) => Read(VIEW),
        ("POST", ["backups"]) => Write(MANAGE, "server backup"),
        // Replaces the files of the server.
        ("PUT", ["backups"]) => Write(DELETE, "backup restore"),
        ("POST", ["rescue"]) => Write(MANAGE, "rescue mode start"),
        ("DELETE", ["rescue"]) => Write(MANAGE, "rescue mode end"),
        ("POST", ["reinstall"]) => Write(DELETE, "server reinstall"),

        ("POST", ["terminal-ticket"]) => Write(ACCESS, "terminal"),
        ("PATCH", ["root-password"]) => Write(ACCESS, "root password change"),
        ("GET", ["linux-users" | "ssh-keys"]) => Read(ACCESS),
        ("POST", ["linux-users"]) => Write(ACCESS, "Linux user creation"),
        ("POST", ["ssh-keys"]) => Write(ACCESS, "SSH key addition"),
        ("DELETE", ["ssh-keys"]) => Write(ACCESS, "SSH key removal"),

        ("GET", ["apps"]) if call.credentials => Write(ACCESS, "app sign-in details"),
        ("GET", ["apps"]) => Read(VIEW),
        ("POST", ["apps"]) => Write(MANAGE, "app installation"),
        ("PATCH", ["apps"]) => Write(MANAGE, "app change"),
        // Its data goes with it.
        ("DELETE", ["apps"]) => Write(DELETE, "app removal"),

        ("POST", ["domains", "check"]) => Read(MANAGE),
        ("POST", ["domains"]) => Write(MANAGE, "web domain addition"),
        ("PATCH", ["domains"]) => Write(MANAGE, "web domain change"),
        ("DELETE", ["domains"]) => Write(MANAGE, "web domain removal"),

        // A creation that failed was refunded: trying again pays for it again.
        ("POST", ["retry-provisioning"]) => Write(SPEND, "new try to create the server"),
        ("GET", ["upgrade" | "storage-addon"]) => Read(SPEND),
        ("POST", ["upgrade"]) => Write(SPEND, "plan upgrade"),
        ("POST", ["storage-addon"]) => Write(SPEND, "storage purchase"),
        ("GET", ["backups", "option"]) => Read(SPEND),
        ("POST", ["backups", "option"]) => Write(SPEND, "backups turned on"),
        ("DELETE", ["backups", "option"]) => Write(SPEND, "backups turned off"),
        ("PATCH", ["subscription"]) => match call.action {
            Some("schedule_cancel") => Write(DELETE, "server cancellation"),
            Some("resume") => Write(DELETE, "server cancellation withdrawn"),
            Some("set_billing_period") => Write(SPEND, "billing period change"),
            _ => Closed,
        },
        _ => Closed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ADMIN: &[&str] = &[VIEW, MANAGE, ACCESS, DELETE, BILLING, SPEND];
    const TECHNICAL: &[&str] = &[VIEW, MANAGE, ACCESS];
    const BILLING_ROLE: &[&str] = &[VIEW, BILLING];
    const VIEWER: &[&str] = &[VIEW];

    fn allowed(role: &[&str], call: Call) -> bool {
        match rule(call) {
            Rule::Open => true,
            Rule::Read(permission) | Rule::Write(permission, _) => role.contains(&permission),
            Rule::Closed => false,
        }
    }

    fn call<'a>(method: &'a str, path: &'a str) -> Call<'a> {
        Call { method, path, ..Call::default() }
    }

    /// Checks who may make a call: administrator, technical, billing, read only.
    fn check(call: Call, expected: [bool; 4]) {
        let actual = [ADMIN, TECHNICAL, BILLING_ROLE, VIEWER].map(|role| allowed(role, call));
        assert_eq!(actual, expected, "{call:?}");
    }

    #[test]
    fn each_role_on_each_route() {
        let everyone = [true; 4];
        let technical = [true, true, false, false];
        let billing = [true, false, true, false];
        let admin = [true, false, false, false];
        let cases: &[(&str, &str, [bool; 4])] = &[
            ("GET", "/api/hosts", everyone),
            ("GET", "/api/profile", everyone),
            ("GET", "/api/instances", everyone),
            ("HEAD", "/api/instances", everyone),
            ("GET", "/api/instances/i", everyone),
            ("GET", "/api/instances/i/events", everyone),
            ("GET", "/api/instances/i/metrics", everyone),
            ("GET", "/api/instances/i/snapshots", everyone),
            ("GET", "/api/instances/i/backups", everyone),
            ("GET", "/api/instances/i/apps", everyone),
            ("GET", "/api/instances/i/domains", everyone),
            ("GET", "/api/databases", everyone),
            ("GET", "/api/databases/d", everyone),
            ("POST", "/api/instances/i/snapshots", technical),
            ("POST", "/api/instances/i/backups", technical),
            ("POST", "/api/instances/i/rescue", technical),
            ("DELETE", "/api/instances/i/rescue", technical),
            ("POST", "/api/instances/i/apps", technical),
            ("PATCH", "/api/instances/i/apps", technical),
            ("POST", "/api/instances/i/domains", technical),
            ("PATCH", "/api/instances/i/domains", technical),
            ("DELETE", "/api/instances/i/domains", technical),
            ("POST", "/api/instances/i/domains/check", technical),
            ("POST", "/api/instances/i/terminal-ticket", technical),
            ("PATCH", "/api/instances/i/root-password", technical),
            ("GET", "/api/instances/i/linux-users", technical),
            ("POST", "/api/instances/i/linux-users", technical),
            ("GET", "/api/instances/i/ssh-keys", technical),
            ("POST", "/api/instances/i/ssh-keys", technical),
            ("DELETE", "/api/instances/i/ssh-keys", technical),
            ("GET", "/api/databases/d/backups/b", technical),
            ("PUT", "/api/instances/i/snapshots", admin),
            ("DELETE", "/api/instances/i/snapshots", admin),
            ("PUT", "/api/instances/i/backups", admin),
            ("GET", "/api/instances/i/backups/option", admin),
            ("POST", "/api/instances/i/backups/option", admin),
            ("DELETE", "/api/instances/i/backups/option", admin),
            ("POST", "/api/instances/i/reinstall", admin),
            ("DELETE", "/api/instances/i/apps", admin),
            ("POST", "/api/orders", admin),
            ("POST", "/api/databases", admin),
            ("GET", "/api/promo", admin),
            ("POST", "/api/promo", admin),
            ("GET", "/api/custom-offers/o", admin),
            ("POST", "/api/instances/i/retry-provisioning", admin),
            ("GET", "/api/instances/i/upgrade", admin),
            ("POST", "/api/instances/i/upgrade", admin),
            ("GET", "/api/instances/i/storage-addon", admin),
            ("POST", "/api/instances/i/storage-addon", admin),
            ("GET", "/api/billing", billing),
            ("GET", "/api/billing/documents/d/download", billing),
            ("GET", "/api/history", billing),
        ];
        for (method, path, expected) in cases {
            check(call(method, path), *expected);
        }
        let action = |method, path, action| Call { method, path, action: Some(action), ..Call::default() };
        for name in ["start", "restart", "freeze", "stop"] {
            check(action("POST", "/api/instances/i/actions", name), technical);
        }
        for name in ["start", "stop", "restart", "backup", "access", "reset-password"] {
            check(action("POST", "/api/databases/d", name), technical);
        }
        check(action("POST", "/api/databases/d", "restore"), admin);
        for name in ["schedule_cancel", "resume", "set_billing_period"] {
            check(action("PATCH", "/api/instances/i/subscription", name), admin);
        }
        check(Call { method: "GET", path: "/api/instances/i/apps", credentials: true, ..Call::default() }, technical);
    }

    #[test]
    fn the_rest_stays_with_the_owner() {
        for (method, path) in [
            ("PATCH", "/api/profile"),
            ("PUT", "/api/profile/billing"),
            ("POST", "/api/profile/password"),
            ("DELETE", "/api/profile/2fa"),
            ("PUT", "/api/profile/delete-account"),
            ("POST", "/api/free-vps/requests"),
            ("GET", "/api/free-vps/requests/me"),
            ("DELETE", "/api/free-vps/requests/r"),
            ("GET", "/api/free-vps/status"),
            ("POST", "/api/free-vps/waitlist"),
            ("DELETE", "/api/free-vps/waitlist"),
            ("GET", "/api/instant/projects"),
            ("POST", "/api/instant/projects"),
            ("DELETE", "/api/instant/projects/p"),
            ("POST", "/api/admin"),
            ("POST", "/api/internal"),
            // Unknown routes, methods and actions.
            ("GET", "/api/anything-new"),
            ("POST", "/api/instances"),
            ("DELETE", "/api/instances/i"),
            ("GET", "/api/instances/i/anything-new"),
            ("GET", "/api/instances/i/events/"),
            ("POST", "/api/instances/i/actions"),
            ("POST", "/api/databases/d"),
            ("PATCH", "/api/instances/i/subscription"),
        ] {
            check(call(method, path), [false; 4]);
        }
        check(Call { method: "PATCH", path: "/api/instances/i/subscription", action: Some("reactivate_free"), ..Call::default() }, [false; 4]);
        check(Call { method: "POST", path: "/api/orders", free_grant: true, ..Call::default() }, [false; 4]);
    }

    /// Every route of app.rs is decided here: one that is added there must be added to a list below.
    #[test]
    fn every_route_of_the_portal_is_decided() {
        const CLOSED: &[&str] = &[
            "/api/profile/password",
            "/api/profile/2fa",
            "/api/profile/delete-account",
            "/api/profile/billing",
            "/api/free-vps/requests",
            "/api/free-vps/requests/me",
            "/api/free-vps/status",
            "/api/free-vps/waitlist",
            "/api/free-vps/requests/{id}",
            "/api/admin",
            "/api/internal",
            "/api/instant/quota",
            "/api/instant/domain-target",
            "/api/instant/domains/check",
            "/api/instant/projects/{id}/domain",
            "/api/instant/projects",
            "/api/instant/projects/{id}",
            "/api/instant/projects/{id}/redeploy",
            "/api/instant/projects/{id}/databases",
            "/api/instant/projects/{id}/databases/{db_id}",
            "/api/instant/deployments/{id}/logs",
        ];
        const ACTIONS: &[&str] = &["start", "schedule_cancel"];
        let source = include_str!("app.rs").split("#[cfg(test)]").next().unwrap_or("");
        let routes: Vec<&str> = source.split('"').filter(|text| text.starts_with("/api/") && !text.contains(char::is_whitespace)).collect();
        assert!(routes.len() > 50, "{}", routes.len());
        for path in routes {
            if path == "/api/" || path == "/api/instances//domains/check" {
                continue;
            }
            let open = ["GET", "POST", "PUT", "PATCH", "DELETE"].iter().any(|method| {
                rule(call(method, path)) != Rule::Closed
                    || ACTIONS.iter().any(|action| rule(Call { method, path, action: Some(action), ..Call::default() }) != Rule::Closed)
            });
            assert_eq!(open, !CLOSED.contains(&path), "{path}");
        }
    }
}
