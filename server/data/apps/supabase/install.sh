
install_docker
assert_port_free "$PORT"
ensure_tools git openssl
if [ ! -f "$COMPOSE_DIR/docker-compose.yml" ]; then
  rm -rf "$APP_DIR/repo" "$COMPOSE_DIR"
  git clone --depth 1 --filter=blob:none --sparse --branch v1.26.08 https://github.com/supabase/supabase "$APP_DIR/repo"
  git -C "$APP_DIR/repo" sparse-checkout set docker
  cp -R "$APP_DIR/repo/docker" "$COMPOSE_DIR"
  rm -rf "$APP_DIR/repo"
fi
cd "$COMPOSE_DIR"
if [ ! -f .env ]; then
  cp .env.example .env
  sh ./utils/generate-keys.sh --update-env
fi
chmod 600 .env
set_supabase() { if grep -q "^$1=" .env; then sed -i "s|^$1=.*|$1=$2|" .env; else printf '%s=%s\n' "$1" "$2" >> .env; fi; }
set_supabase SUPABASE_PUBLIC_URL "$APP_URL"
set_supabase API_EXTERNAL_URL "$APP_URL/auth/v1"
set_supabase SITE_URL "$APP_URL"
set_supabase KONG_HTTP_PORT 8111
set_supabase KONG_HTTPS_PORT 8112
set_supabase POOLER_TENANT_ID kmerhosting
set_supabase DASHBOARD_USERNAME supabase
step "Pulling Supabase images"
compose pull --quiet
step "Starting Supabase"
compose up -d
wait_http "$PORT" "$MINUTES"


write_credentials <<KMERHOSTINGCREDENTIALS
Supabase Studio: $APP_URL
  User: $(sed -n 's/^DASHBOARD_USERNAME=//p' "$COMPOSE_DIR/.env")
  Password: $(sed -n 's/^DASHBOARD_PASSWORD=//p' "$COMPOSE_DIR/.env")

API URL: $APP_URL
  Anon key: $(sed -n 's/^ANON_KEY=//p' "$COMPOSE_DIR/.env")
  Service role key (keep it secret): $(sed -n 's/^SERVICE_ROLE_KEY=//p' "$COMPOSE_DIR/.env")

Postgres password: $(sed -n 's/^POSTGRES_PASSWORD=//p' "$COMPOSE_DIR/.env")
Settings: $COMPOSE_DIR/.env

Installed by KmerHosting. Logs: /var/log/kmerhosting-apps/$SLUG.log
KMERHOSTINGCREDENTIALS

mark_installed
