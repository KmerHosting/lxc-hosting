
install_docker
assert_port_free "$PORT"
ensure_tools curl
mkdir -p "$COMPOSE_DIR"
touch "$APP_DIR/.env"; chmod 600 "$APP_DIR/.env"
setenv APP_DOMAIN "$APP_DOMAIN"
setenv APP_URL "$APP_URL"
secret SECRET_KEY 48
cat > "$COMPOSE_DIR/compose.yaml" <<'KMERHOSTINGCOMPOSE'
services:
  open-webui:
    image: ghcr.io/open-webui/open-webui:v0.13.5
    restart: unless-stopped
    ports:
      - "0.0.0.0:8132:8080"
    environment:
      WEBUI_URL: ${APP_URL}
      WEBUI_SECRET_KEY: ${SECRET_KEY}
    volumes:
      - data:/app/backend/data
volumes:
  data:
KMERHOSTINGCOMPOSE
step "Pulling images"
compose --env-file "$APP_DIR/.env" -f "$COMPOSE_DIR/compose.yaml" pull --quiet
step "Starting containers"
compose --env-file "$APP_DIR/.env" -f "$COMPOSE_DIR/compose.yaml" up -d
wait_http "$PORT" "$MINUTES"


write_credentials <<KMERHOSTINGCREDENTIALS
Open $APP_URL and register: the first account becomes the administrator.
Add an OpenAI-compatible API key in the admin settings to chat.

Installed by KmerHosting. Logs: /var/log/kmerhosting-apps/$SLUG.log
KMERHOSTINGCREDENTIALS

mark_installed
