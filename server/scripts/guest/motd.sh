
set -u
{
  printf '%b\n' ''
  printf '%b\n' '\033[38;2;37;99;235mThanks for using KmerHosting.\033[0m'
  printf '%b\n' ''
} > /etc/motd

for script in 00-header 10-help-text 10-uname 50-landscape-sysinfo 50-motd-news 60-unminimize 90-updates-available 91-release-upgrade 91-contract-ua-esm-status; do
  if [ -f "/etc/update-motd.d/$script" ]; then chmod -x "/etc/update-motd.d/$script"; fi
done
if [ -f /etc/default/motd-news ]; then sed -i 's/^ENABLED=.*/ENABLED=0/' /etc/default/motd-news; fi
if command -v systemctl >/dev/null 2>&1; then systemctl disable --now motd-news.timer >/dev/null 2>&1 || true; fi
rm -f /etc/legal /var/cache/motd-news /run/motd.dynamic
