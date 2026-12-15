
install_docker
assert_port_free "$PORT"
ensure_tools curl
mkdir -p "$COMPOSE_DIR"
touch "$APP_DIR/.env"; chmod 600 "$APP_DIR/.env"
setenv APP_DOMAIN "$APP_DOMAIN"
setenv APP_URL "$APP_URL"
secret ENCRYPTION_KEY 48
cat > "$COMPOSE_DIR/compose.yaml" <<'KMERHOSTINGCOMPOSE'
services:
  n8n:
    image: n8nio/n8n:2.49.8
    restart: unless-stopped
    ports:
      - "0.0.0.0:8108:5678"
    environment:
      N8N_HOST: ${APP_DOMAIN}
      N8N_PORT: "5678"
      N8N_PROTOCOL: https
      N8N_PROXY_HOPS: "1"
      N8N_EDITOR_BASE_URL: ${APP_URL}/
      WEBHOOK_URL: ${APP_URL}/
      N8N_ENCRYPTION_KEY: ${ENCRYPTION_KEY}
      N8N_RUNNERS_ENABLED: "true"
      GENERIC_TIMEZONE: Etc/UTC
    volumes:
      - data:/home/node/.n8n
volumes:
  data:
KMERHOSTINGCOMPOSE
step "Pulling images"
compose --env-file "$APP_DIR/.env" -f "$COMPOSE_DIR/compose.yaml" pull --quiet
step "Starting containers"
compose --env-file "$APP_DIR/.env" -f "$COMPOSE_DIR/compose.yaml" up -d
wait_http "$PORT" "$MINUTES"


write_credentials <<KMERHOSTINGCREDENTIALS
Open $APP_URL to create the owner account.

Installed by KmerHosting. Logs: /var/log/kmerhosting-apps/$SLUG.log
KMERHOSTINGCREDENTIALS

mark_installed
