OLD_DOMAIN='kmh-old-domain.invalid'
OLD_URL="https://$OLD_DOMAIN"
# The old URL as a sed pattern (dots escaped).
OLD_URL_RE="$(printf '%s' "$OLD_URL" | sed 's/[.]/\\./g')"
[ -f "$APP_DIR/.installed" ] || fail "$SLUG is not installed on this server"
touch "$APP_DIR/.env"; chmod 600 "$APP_DIR/.env"
setenv APP_DOMAIN "$APP_DOMAIN"
setenv APP_URL "$APP_URL"

step "Applying the new address"
compose --env-file "$APP_DIR/.env" -f "$COMPOSE_DIR/compose.yaml" up -d
wait_http "$PORT" "$MINUTES"


step "Adding the new address to the Matomo trusted hosts"
compose --env-file "$APP_DIR/.env" -f "$COMPOSE_DIR/compose.yaml" exec -T -u www-data matomo sh -c '
  f=/var/www/html/config/config.ini.php
  [ -f "$f" ] || exit 3
  grep -qF "trusted_hosts[] = \"$1\"" "$f" || php /var/www/html/console config:set "General.trusted_hosts[]=\"$1\""
' sh "$APP_DOMAIN" || step "Matomo is not set up yet: nothing to update"

if [ -f "$APP_DIR/credentials.txt" ]; then
  sed -i "s|$OLD_URL_RE|$APP_URL|g" "$APP_DIR/credentials.txt"
fi
step "Address changed from $OLD_DOMAIN to $APP_DOMAIN"
