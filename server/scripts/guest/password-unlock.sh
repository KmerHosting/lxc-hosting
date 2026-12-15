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
passwd -u root >/dev/null 2>&1 || true
chage -E -1 root >/dev/null 2>&1 || true
# Root gets bash when the image has it; its shell must exist and, for pam_shells (Void), be
# listed in /etc/shells.
current_shell="$(awk -F: '$1 == "root" { print $7 }' /etc/passwd)"
if [ -x /bin/bash ]; then
  target_shell=/bin/bash
elif [ -x "$current_shell" ]; then
  target_shell="$current_shell"
else
  target_shell=/bin/sh
fi
if [ "$target_shell" != "$current_shell" ]; then
  usermod -s "$target_shell" root >/dev/null 2>&1 \
    || sed -i "s#^\(root:[^:]*:[^:]*:[^:]*:[^:]*:[^:]*:\).*#\1$target_shell#" /etc/passwd
fi
if [ -f /etc/shells ] && ! grep -qx "$target_shell" /etc/shells; then
  echo "$target_shell" >> /etc/shells
fi
