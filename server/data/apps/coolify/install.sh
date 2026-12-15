
ensure_tools curl bash
assert_port_free "$PORT"
curl -fsSL https://cdn.coollabs.io/coolify/install.sh -o "$APP_DIR/install.sh"
step "Running the Coolify installer"
bash "$APP_DIR/install.sh" 4.7.9
wait_http "$PORT" "$MINUTES"


write_credentials <<KMERHOSTINGCREDENTIALS
Open $APP_URL and register right away: the first account becomes the administrator.

Installed by KmerHosting. Logs: /var/log/kmerhosting-apps/$SLUG.log
KMERHOSTINGCREDENTIALS

mark_installed
