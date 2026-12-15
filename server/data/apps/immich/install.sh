
install_docker
assert_port_free "$PORT"
ensure_tools curl
mkdir -p "$COMPOSE_DIR"
base="https://github.com/immich-app/immich/releases/download/v3.4.2"
curl -fsSL "$base/docker-compose.yml" -o "$COMPOSE_DIR/docker-compose.yml"
# Only the private IPv4 of the server, like the other apps.
sed -i "s/- '2283:2283'/- '0.0.0.0:2283:2283'/" "$COMPOSE_DIR/docker-compose.yml"
if [ ! -f "$COMPOSE_DIR/.env" ]; then
  curl -fsSL "$base/example.env" -o "$COMPOSE_DIR/.env"
  sed -i "s|^DB_PASSWORD=.*|DB_PASSWORD=$(rand 32)|" "$COMPOSE_DIR/.env"
fi
sed -i "s|^IMMICH_VERSION=.*|IMMICH_VERSION=v3.4.2|" "$COMPOSE_DIR/.env"
grep -q '^IMMICH_VERSION=' "$COMPOSE_DIR/.env" || echo 'IMMICH_VERSION=v3.4.2' >> "$COMPOSE_DIR/.env"
chmod 600 "$COMPOSE_DIR/.env"
step "Starting Immich"
compose up -d --quiet-pull
wait_http "$PORT" "$MINUTES"


write_credentials <<KMERHOSTINGCREDENTIALS
Open $APP_URL and register: the first account becomes the administrator.
Photos are stored in $APP_DIR/stack/library.

Installed by KmerHosting. Logs: /var/log/kmerhosting-apps/$SLUG.log
KMERHOSTINGCREDENTIALS

mark_installed
