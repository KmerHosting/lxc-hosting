# Server backups

`kh-backup` makes, lists, restores and removes the backups of one server (see the top of the file).
The portal calls it. `install-backup.sh` installs it with its store on an LXD host.

- **Store:** `/var/lib/kh-backup/store`, on the same host for now, encrypted, served on 127.0.0.1 only.
- **Settings:** `/etc/kmerhosting/kh-backup.env`. **Password:** `/etc/kmerhosting/kh-backup.pass`.
  Without this password the backups cannot be read: keep a copy of it outside the host.
- **Free space:** no new backup when the host has less than `KH_RESERVE_GB` (40 GB) free.

## Move the store to another server

The store is one folder and one address. Nothing changes in the portal or for the customers.

1. On the new server: install `rest-server`, with a TLS certificate for its IP address, and a
   firewall that only lets the LXD host in. Copy `htpasswd` there.
2. On the host: `rsync -aH /var/lib/kh-backup/store/ new-server:/var/lib/kh-backup/store/` (long, no stop).
3. `systemctl disable --now kh-backup-store`, then the same `rsync` with `--delete` (short).
4. In `kh-backup.env`: put the new address in `RESTIC_REPOSITORY` (`rest:https://host:...@IP:8123/host/`),
   the certificate in `KH_BACKUP_CACERT`, and remove `KH_STORE_DIR`.
5. `kh-backup list <server>` must show the same backups, then run one backup and `kh-backup maintain`.
6. Delete the old folder only after these checks.

`test.sh` does all of this on a throwaway machine (workflow `backup-engine.yml`).
