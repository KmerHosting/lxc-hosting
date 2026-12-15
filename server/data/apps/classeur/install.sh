
ensure_tools curl bash
assert_port_free "$PORT"
step "Downloading the Classeur installer"
curl -fsSL --retry 3 -o "$APP_DIR/install.sh" https://github.com/toscani-tenekeu/classeur/releases/download/v1.0.2/install.sh
step "Running the Classeur installer"
CLASSEUR_VERSION=v1.0.2 CLASSEUR_PORT="$PORT" CLASSEUR_URL="$APP_URL" bash "$APP_DIR/install.sh"
wait_http "$PORT" "$MINUTES"


write_credentials <<KMERHOSTINGCREDENTIALS
Sign in at $APP_URL
$(cat /opt/classeur/data/first-run.txt 2>/dev/null || echo "Use the password you set in Classeur.")

Installed by KmerHosting. Logs: /var/log/kmerhosting-apps/$SLUG.log
KMERHOSTINGCREDENTIALS

mark_installed
