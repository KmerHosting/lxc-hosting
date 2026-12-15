
install_docker
assert_port_free "$PORT"
ensure_tools curl
mkdir -p "$COMPOSE_DIR"
touch "$APP_DIR/.env"; chmod 600 "$APP_DIR/.env"
setenv APP_DOMAIN "$APP_DOMAIN"
setenv APP_URL "$APP_URL"
secret JWT_SECRET 48
cat > "$COMPOSE_DIR/compose.yaml" <<'KMERHOSTINGCOMPOSE'
services:
  vikunja:
    image: vikunja/vikunja:2.8.0
    restart: unless-stopped
    user: "0:0"
    ports:
      - "0.0.0.0:8135:3456"
    environment:
      VIKUNJA_SERVICE_PUBLICURL: ${APP_URL}/
      VIKUNJA_SERVICE_JWTSECRET: ${JWT_SECRET}
      VIKUNJA_DATABASE_TYPE: sqlite
      VIKUNJA_DATABASE_PATH: /db/vikunja.db
    volumes:
      - files:/app/vikunja/files
      - db:/db
volumes:
  files:
  db:
KMERHOSTINGCOMPOSE
step "Pulling images"
compose --env-file "$APP_DIR/.env" -f "$COMPOSE_DIR/compose.yaml" pull --quiet
step "Starting containers"
compose --env-file "$APP_DIR/.env" -f "$COMPOSE_DIR/compose.yaml" up -d
wait_http "$PORT" "$MINUTES"


write_credentials <<KMERHOSTINGCREDENTIALS
Open $APP_URL and register the first account.

Installed by KmerHosting. Logs: /var/log/kmerhosting-apps/$SLUG.log
KMERHOSTINGCREDENTIALS

mark_installed
