
install_docker
assert_port_free "$PORT"
ensure_tools curl
mkdir -p "$COMPOSE_DIR"
touch "$APP_DIR/.env"; chmod 600 "$APP_DIR/.env"
setenv APP_DOMAIN "$APP_DOMAIN"
setenv APP_URL "$APP_URL"
secret DB_PASSWORD 32
secret MASTER_PASSWORD 24
cat > "$COMPOSE_DIR/odoo.conf" <<ODOOCONF
[options]
admin_passwd = $(envget MASTER_PASSWORD)
db_host = db
db_port = 5432
db_user = odoo
db_password = $(envget DB_PASSWORD)
proxy_mode = True
ODOOCONF
chmod 644 "$COMPOSE_DIR/odoo.conf"
cat > "$COMPOSE_DIR/compose.yaml" <<'KMERHOSTINGCOMPOSE'
services:
  db:
    image: postgres:17.12-alpine
    restart: unless-stopped
    environment:
      POSTGRES_DB: postgres
      POSTGRES_USER: odoo
      POSTGRES_PASSWORD: ${DB_PASSWORD}
    volumes:
      - db:/var/lib/postgresql/data
    healthcheck:
      test: ["CMD-SHELL", "pg_isready -U odoo -d postgres"]
      interval: 10s
      timeout: 5s
      retries: 30
  odoo:
    image: odoo:19.0-20261123
    restart: unless-stopped
    depends_on:
      db:
        condition: service_healthy
    ports:
      - "0.0.0.0:8122:8069"
    volumes:
      - ./odoo.conf:/etc/odoo/odoo.conf:ro
      - data:/var/lib/odoo
volumes:
  db:
  data:
KMERHOSTINGCOMPOSE
step "Pulling images"
compose --env-file "$APP_DIR/.env" -f "$COMPOSE_DIR/compose.yaml" pull --quiet
step "Starting containers"
compose --env-file "$APP_DIR/.env" -f "$COMPOSE_DIR/compose.yaml" up -d
wait_http "$PORT" "$MINUTES"


write_credentials <<KMERHOSTINGCREDENTIALS
Open $APP_URL to create your first database.
  Master password: $(envget MASTER_PASSWORD)

Installed by KmerHosting. Logs: /var/log/kmerhosting-apps/$SLUG.log
KMERHOSTINGCREDENTIALS

mark_installed
