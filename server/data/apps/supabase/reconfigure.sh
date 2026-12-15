OLD_DOMAIN='kmh-old-domain.invalid'
OLD_URL="https://$OLD_DOMAIN"
# The old URL as a sed pattern (dots escaped).
OLD_URL_RE="$(printf '%s' "$OLD_URL" | sed 's/[.]/\\./g')"
[ -f "$APP_DIR/.installed" ] || fail "$SLUG is not installed on this server"
touch "$APP_DIR/.env"; chmod 600 "$APP_DIR/.env"
setenv APP_DOMAIN "$APP_DOMAIN"
setenv APP_URL "$APP_URL"

step "Updating the Supabase URLs"
cd "$COMPOSE_DIR"
set_supabase() { if grep -q "^$1=" .env; then sed -i "s|^$1=.*|$1=$2|" .env; else printf '%s=%s\n' "$1" "$2" >> .env; fi; }
set_supabase SUPABASE_PUBLIC_URL "$APP_URL"
set_supabase API_EXTERNAL_URL "$APP_URL/auth/v1"
# SITE_URL is the address of the customer's own front end once they set it: only follow the move
# while it is still the Supabase address.
if [ "$(sed -n 's/^SITE_URL=//p' .env | tail -n 1)" = "$OLD_URL" ]; then set_supabase SITE_URL "$APP_URL"; fi
compose up -d
wait_http "$PORT" "$MINUTES"


if [ -f "$APP_DIR/credentials.txt" ]; then
  sed -i "s|$OLD_URL_RE|$APP_URL|g" "$APP_DIR/credentials.txt"
fi
step "Address changed from $OLD_DOMAIN to $APP_DOMAIN"
