
install_docker
assert_port_free "$PORT"
ensure_tools curl
mkdir -p "$COMPOSE_DIR"
touch "$APP_DIR/.env"; chmod 600 "$APP_DIR/.env"
setenv APP_DOMAIN "$APP_DOMAIN"
setenv APP_URL "$APP_URL"

cat > "$COMPOSE_DIR/compose.yaml" <<'KMERHOSTINGCOMPOSE'
services:
  uptime-kuma:
    image: louislam/uptime-kuma:2.5.12
    restart: unless-stopped
    ports:
      - "0.0.0.0:8110:3001"
    volumes:
      - data:/app/data
volumes:
  data:
KMERHOSTINGCOMPOSE
step "Pulling images"
compose --env-file "$APP_DIR/.env" -f "$COMPOSE_DIR/compose.yaml" pull --quiet
step "Starting containers"
compose --env-file "$APP_DIR/.env" -f "$COMPOSE_DIR/compose.yaml" up -d
wait_http "$PORT" "$MINUTES"


write_credentials <<KMERHOSTINGCREDENTIALS
Open $APP_URL to finish the setup and create your administrator account.

Installed by KmerHosting. Logs: /var/log/kmerhosting-apps/$SLUG.log
KMERHOSTINGCREDENTIALS

mark_installed
