
install_docker
assert_port_free "$PORT"
ensure_tools curl
mkdir -p "$COMPOSE_DIR"
touch "$APP_DIR/.env"; chmod 600 "$APP_DIR/.env"
setenv APP_DOMAIN "$APP_DOMAIN"
setenv APP_URL "$APP_URL"
secret ADMIN_PASSWORD 24
cat > "$COMPOSE_DIR/compose.yaml" <<'KMERHOSTINGCOMPOSE'
services:
  grafana:
    image: grafana/grafana-oss:13.0.2
    restart: unless-stopped
    ports:
      - "0.0.0.0:8124:3000"
    environment:
      GF_SERVER_ROOT_URL: ${APP_URL}/
      GF_SECURITY_ADMIN_USER: admin
      GF_SECURITY_ADMIN_PASSWORD: ${ADMIN_PASSWORD}
    volumes:
      - data:/var/lib/grafana
volumes:
  data:
KMERHOSTINGCOMPOSE
step "Pulling images"
compose --env-file "$APP_DIR/.env" -f "$COMPOSE_DIR/compose.yaml" pull --quiet
step "Starting containers"
compose --env-file "$APP_DIR/.env" -f "$COMPOSE_DIR/compose.yaml" up -d
wait_http "$PORT" "$MINUTES"


write_credentials <<KMERHOSTINGCREDENTIALS
Sign in at $APP_URL
  User: admin
  Password: $(envget ADMIN_PASSWORD)

Installed by KmerHosting. Logs: /var/log/kmerhosting-apps/$SLUG.log
KMERHOSTINGCREDENTIALS

mark_installed
