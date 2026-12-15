
if command -v systemctl >/dev/null 2>&1 && [ -f /etc/systemd/system/balai.service ]; then
  systemctl disable --now balai >/dev/null 2>&1 || true
  rm -f /etc/systemd/system/balai.service
  systemctl daemon-reload || true
fi
if [ -f /etc/init.d/balai ]; then
  rc-service balai stop >/dev/null 2>&1 || true
  rc-update del balai default >/dev/null 2>&1 || true
  rm -f /etc/init.d/balai
fi
rm -f /usr/local/bin/balai
rm -rf /opt/balai /var/lib/balai

cd /
rm -rf "$APP_DIR"
step "Uninstalled"
