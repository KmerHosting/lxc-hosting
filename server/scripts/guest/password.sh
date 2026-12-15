set -e
# ALT keeps hashes in tcb (/etc/tcb/root/shadow), not in /etc/shadow.
root_hash() {
  if [ -r /etc/tcb/root/shadow ]; then
    cut -d: -f2 /etc/tcb/root/shadow
  else
    { getent shadow root 2>/dev/null || grep '^root:' /etc/shadow 2>/dev/null; } | head -n 1 | cut -d: -f2
  fi
}
before="$(root_hash)"
if command -v chpasswd >/dev/null 2>&1; then
  printf '%s\n' __PAIR__ | chpasswd
fi
if [ "$(root_hash)" = "$before" ]; then
  printf '%s\n%s\n' __SECRET__ __SECRET__ | passwd root >/dev/null 2>&1 || true
fi
if [ -n "$before" ] && [ "$(root_hash)" = "$before" ]; then
  echo "the root password did not change" >&2
  exit 1
fi
