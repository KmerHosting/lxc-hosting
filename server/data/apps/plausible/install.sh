
install_docker
assert_port_free "$PORT"
ensure_tools git
if [ ! -d "$COMPOSE_DIR/.git" ]; then
  rm -rf "$COMPOSE_DIR"
  git clone --depth 1 --branch v3.2.2 --single-branch https://github.com/plausible/community-edition "$COMPOSE_DIR"
fi
secret SECRET_KEY_BASE 64
secret TOTP_VAULT_KEY 32
umask 077
cat > "$COMPOSE_DIR/.env" <<PLAUSIBLEENV
BASE_URL=$APP_URL
SECRET_KEY_BASE=$(envget SECRET_KEY_BASE)
TOTP_VAULT_KEY=$(printf '%s' "$(envget TOTP_VAULT_KEY)" | head -c 32 | base64 | tr -d '\n')
HTTP_PORT=8000
PLAUSIBLEENV
umask 022
cat > "$COMPOSE_DIR/compose.override.yml" <<'PLAUSIBLEOVERRIDE'
services:
  plausible:
    ports:
      - "0.0.0.0:8117:8000"
PLAUSIBLEOVERRIDE
step "Starting Plausible"
compose up -d --quiet-pull
wait_http "$PORT" "$MINUTES"


write_credentials <<KMERHOSTINGCREDENTIALS
Open $APP_URL and register: the first account becomes the owner.

Installed by KmerHosting. Logs: /var/log/kmerhosting-apps/$SLUG.log
KMERHOSTINGCREDENTIALS

mark_installed
