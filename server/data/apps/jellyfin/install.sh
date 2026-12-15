
install_docker
assert_port_free "$PORT"
ensure_tools curl
mkdir -p "$COMPOSE_DIR"
touch "$APP_DIR/.env"; chmod 600 "$APP_DIR/.env"
setenv APP_DOMAIN "$APP_DOMAIN"
setenv APP_URL "$APP_URL"
mkdir -p "$APP_DIR/media"
cat > "$COMPOSE_DIR/compose.yaml" <<'KMERHOSTINGCOMPOSE'
services:
  jellyfin:
    image: jellyfin/jellyfin:12.4.20261026-211555
    restart: unless-stopped
    ports:
      - "0.0.0.0:8126:8096"
    environment:
      JELLYFIN_PublishedServerUrl: ${APP_URL}
    volumes:
      - config:/config
      - cache:/cache
      - /opt/kmerhosting-apps/jellyfin/media:/media
volumes:
  config:
  cache:
KMERHOSTINGCOMPOSE
step "Pulling images"
compose --env-file "$APP_DIR/.env" -f "$COMPOSE_DIR/compose.yaml" pull --quiet
step "Starting containers"
compose --env-file "$APP_DIR/.env" -f "$COMPOSE_DIR/compose.yaml" up -d
wait_http "$PORT" "$MINUTES"


write_credentials <<KMERHOSTINGCREDENTIALS
Open $APP_URL to finish the setup and create your administrator account.
Put your media in /opt/kmerhosting-apps/jellyfin/media (shown as /media in Jellyfin).

Installed by KmerHosting. Logs: /var/log/kmerhosting-apps/$SLUG.log
KMERHOSTINGCREDENTIALS

mark_installed
