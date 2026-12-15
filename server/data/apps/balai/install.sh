
ensure_tools curl bash
assert_port_free "$PORT"
step "Downloading the Balai installer"
curl -fsSL --retry 3 -o "$APP_DIR/install.sh" https://github.com/toscani-tenekeu/balai/releases/download/v1.1.0/install.sh
step "Running the Balai installer"
BALAI_VERSION=v1.1.0 BALAI_PORT="$PORT" BALAI_URL="$APP_URL" bash "$APP_DIR/install.sh"
wait_http "$PORT" "$MINUTES"


write_credentials <<KMERHOSTINGCREDENTIALS
Sign in at $APP_URL
$(cat /var/lib/balai/first-run.txt 2>/dev/null || cat /opt/balai/data/first-run.txt 2>/dev/null || echo "Use the password you set in Balai.")

Installed by KmerHosting. Logs: /var/log/kmerhosting-apps/$SLUG.log
KMERHOSTINGCREDENTIALS

mark_installed
