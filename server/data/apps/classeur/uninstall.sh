
if command -v systemctl >/dev/null 2>&1 && [ -f /etc/systemd/system/classeur.service ]; then
  systemctl disable --now classeur >/dev/null 2>&1 || true
  rm -f /etc/systemd/system/classeur.service
  systemctl daemon-reload || true
fi
if [ -f /etc/init.d/classeur ]; then
  rc-service classeur stop >/dev/null 2>&1 || true
  rc-update del classeur default >/dev/null 2>&1 || true
  rm -f /etc/init.d/classeur
fi
rm -f /usr/local/bin/classeur
rm -rf /opt/classeur

cd /
rm -rf "$APP_DIR"
step "Uninstalled"
