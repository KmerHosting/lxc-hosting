//! What a customer may read about a problem on their server. The exact cause (commands, addresses,
//! paths, names of programs) stays in the stored record and the logs, for administrators only.
//! Every text here is translated in the interface (section "text" of web/src/lxc-overlay).

use serde_json::Value;

pub const NOT_RESPONDING: &str = "Your server is not responding right now. Nothing was changed. Please try again in a few minutes.";
pub const SYSTEM_UNAVAILABLE: &str = "This system is not available right now. Nothing was changed. Please choose another one.";
pub const REINSTALL_NOT_STARTED: &str = "The reinstall could not start. Nothing was changed. Please try again in a few minutes.";
pub const REINSTALL_FAILED: &str =
    "The new system could not be installed. Snapshots of this server may have been removed. Please try again in a few minutes, or choose another system.";
pub const REINSTALL_SETUP: &str = "The new system is installed. The final setup is in progress.";
pub const REINSTALL_UNFINISHED: &str = "The final setup of the new system takes longer than usual. It continues automatically, you have nothing to do.";
pub const REINSTALL_DONE: &str = "Operating system reinstalled";
pub const CREATION_ATTEMPT_FAILED: &str = "This attempt to create the server did not finish.";
pub const DOMAIN_FAILED: &str = "The domain could not be set up. Check that it points to your server, then try again.";
pub const APP_FAILED: &str = "The app could not be installed. Try again, or uninstall it.";
pub const DATABASE_FAILED: &str = "The database could not be set up. Please try again in a few minutes.";
pub const RESCUE_ACTIVE: &str = "This server is in rescue mode. Leave rescue mode first.";
pub const RESCUE_STARTED: &str = "Rescue mode started";
pub const RESCUE_FAILED: &str = "Rescue mode could not start. Your files were not changed. Please try again in a few minutes, or contact support.";
pub const RESCUE_ENDED: &str = "Rescue mode ended";
pub const RESCUE_ENDED_NO_START: &str = "Rescue mode ended, but the server did not start. Start rescue mode again to repair it, or contact support.";
pub const RESCUE_NOT_READY: &str = "Rescue mode is not ready yet. Please try again in a moment.";
pub const RESCUE_NOT_ACTIVE: &str = "This server is not in rescue mode.";
pub const RESCUE_PAID_PLANS: &str = "Rescue mode is available on paid plans only.";
pub const STORAGE_FAILED: &str = "The storage could not be added. Please try again in a few minutes.";
pub const BACKUPS_NOT_AVAILABLE: &str = "Backups are not available for this server.";
pub const BACKUPS_NEED_RENEWAL: &str = "Backups need active automatic renewal.";
pub const BACKUPS_ALREADY_ON: &str = "Backups are already on for this server.";
pub const BACKUPS_OFF: &str = "Backups are off for this server.";
pub const BACKUPS_NOT_CHANGED: &str = "Backups could not be changed. You were not charged. Please try again in a few minutes.";
pub const BACKUP_DAILY_LIMIT: &str = "You can start one backup every 24 hours.";
pub const BACKUP_IN_PROGRESS: &str = "A backup or a restore is already in progress on this server.";
pub const BACKUP_NOT_FOUND: &str = "This backup no longer exists.";
pub const BACKUP_FAILED: &str = "The last backup could not be made. The next automatic backup will try again.";
pub const BACKUP_NO_SPACE: &str = "The last backup could not be made because the host is low on space. The next automatic backup will try again.";
pub const BACKUPS_NO_ROOM: &str = "Backups cannot be turned on right now. You were not charged. Please try again later, or contact support.";
pub const ORDER_WITHOUT_BACKUPS: &str = "Backups cannot be added to this order right now. You were not charged. You can order the server without them.";
pub const BACKUP_WRONG_HOSTNAME: &str = "The hostname does not match.";
pub const RESTORE_NOT_STARTED: &str = "The restore could not start. Nothing was changed. Please try again in a few minutes.";
pub const RESTORE_FAILED: &str = "The restore did not finish and some files may be missing. Start it again, or contact support.";

/// The message stored before December 31, 2026 when a server could not be created.
const FORMER_CREATION_FAILED: &str = "LXD provisioning failed";
/// Details of an event that are kept for administrators.
const PRIVATE_DETAILS: [&str; 4] = ["error", "stderr", "lxdName", "reinstall"];

/// Whether a stored error describes how the service works rather than what the customer can do.
fn is_internal(text: &str) -> bool {
    const MARKS: [&str; 14] =
        ["command failed", "lxc", "lxd", "bash ", "sh -", "ssh:", "/dev/null", "/var/", "/etc/", "/root/", "10.241.", "certbot", "nginx", "daemon"];
    let lower = text.to_lowercase();
    text.len() > 300 || text.contains('\n') || MARKS.iter().any(|mark| lower.contains(mark))
}

/// A stored error as the customer may read it: itself when it is meant for them, else `instead`.
pub fn public_error(text: &str, instead: &str) -> String {
    if is_internal(text) { instead.to_string() } else { text.to_string() }
}

/// Replaces the `errorMessage` of a row (domain or app) by its public form.
pub fn hide_internal_error(row: &mut Value, instead: &str) {
    if let Some(text) = row.get("errorMessage").and_then(Value::as_str) {
        let public = public_error(text, instead);
        row["errorMessage"] = Value::String(public);
    }
}

/// An event of the activity history without the details kept for administrators.
pub fn public_event(mut event: Value) -> Value {
    let message = event.get("message").and_then(Value::as_str).unwrap_or_default();
    if message == FORMER_CREATION_FAILED {
        event["message"] = Value::String(CREATION_ATTEMPT_FAILED.into());
    } else if message.contains("LXD") {
        event["message"] = Value::String("Server maintenance completed".into());
    }
    if let Some(details) = event.get_mut("metadata").and_then(Value::as_object_mut) {
        for key in PRIVATE_DETAILS {
            details.remove(key);
        }
    }
    event
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_customer_never_reads_commands_or_addresses() {
        for text in [
            "Command failed: bash -lc lxc 'start' 'abc123' </dev/null\nTerminated\n",
            "eth0 did not get 10.241.35.12",
            "LXD instance is unavailable",
            "See the logfile /var/log/letsencrypt/letsencrypt.log",
            "ssh: connect to host 192.0.2.1 port 22: Connection timed out",
        ] {
            assert_eq!(public_error(text, "x"), "x", "{text}");
        }
        let useful = "The operation was interrupted. Retry or uninstall the app.";
        assert_eq!(public_error(useful, "x"), useful);
    }

    #[test]
    fn the_history_keeps_only_public_details() {
        let event = json!({ "id": "1", "message": "LXD provisioning failed", "metadata": { "error": "Command failed: x", "to": "Debian 12" } });
        assert_eq!(public_event(event), json!({ "id": "1", "message": CREATION_ATTEMPT_FAILED, "metadata": { "to": "Debian 12" } }));
        let mut row = json!({ "errorMessage": "Command failed: certbot" });
        hide_internal_error(&mut row, DOMAIN_FAILED);
        assert_eq!(row["errorMessage"], DOMAIN_FAILED);
        let mut row = json!({ "errorMessage": null });
        hide_internal_error(&mut row, DOMAIN_FAILED);
        assert_eq!(row["errorMessage"], Value::Null);
    }

    #[test]
    fn public_texts_are_public() {
        for text in [
            NOT_RESPONDING,
            SYSTEM_UNAVAILABLE,
            REINSTALL_NOT_STARTED,
            REINSTALL_FAILED,
            REINSTALL_SETUP,
            REINSTALL_UNFINISHED,
            DOMAIN_FAILED,
            APP_FAILED,
            DATABASE_FAILED,
            STORAGE_FAILED,
            BACKUPS_NOT_AVAILABLE,
            BACKUPS_NEED_RENEWAL,
            BACKUPS_ALREADY_ON,
            BACKUPS_OFF,
            BACKUPS_NOT_CHANGED,
            BACKUP_DAILY_LIMIT,
            BACKUP_IN_PROGRESS,
            BACKUP_NOT_FOUND,
            BACKUP_FAILED,
            BACKUP_NO_SPACE,
            BACKUPS_NO_ROOM,
            ORDER_WITHOUT_BACKUPS,
            BACKUP_WRONG_HOSTNAME,
            RESTORE_NOT_STARTED,
            RESTORE_FAILED,
            RESCUE_ACTIVE,
            RESCUE_STARTED,
            RESCUE_FAILED,
            RESCUE_ENDED,
            RESCUE_ENDED_NO_START,
            RESCUE_NOT_READY,
            RESCUE_NOT_ACTIVE,
            RESCUE_PAID_PLANS,
        ] {
            assert!(!is_internal(text), "{text}");
        }
    }
}
