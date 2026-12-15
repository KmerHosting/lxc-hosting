
install_docker
assert_port_free "$PORT"
ensure_tools curl
mkdir -p "$COMPOSE_DIR"
touch "$APP_DIR/.env"; chmod 600 "$APP_DIR/.env"
setenv APP_DOMAIN "$APP_DOMAIN"
setenv APP_URL "$APP_URL"

cat > "$COMPOSE_DIR/compose.yaml" <<'KMERHOSTINGCOMPOSE'
services:
  freshrss:
    image: freshrss/freshrss:1.31.0
    restart: unless-stopped
    ports:
      - "0.0.0.0:8134:80"
    environment:
      TZ: Etc/UTC
      CRON_MIN: "*/20"
      TRUSTED_PROXY: 10.0.0.0/8 172.16.0.0/12 192.168.0.0/16
    volumes:
      - data:/var/www/FreshRSS/data
      - extensions:/var/www/FreshRSS/extensions
volumes:
  data:
  extensions:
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
