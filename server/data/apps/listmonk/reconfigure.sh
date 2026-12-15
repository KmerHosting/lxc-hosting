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


step "Setting the listmonk root URL"
if compose --env-file "$APP_DIR/.env" -f "$COMPOSE_DIR/compose.yaml" exec -T db \
  psql -U listmonk -d listmonk -tA -c "UPDATE settings SET value='\"$APP_URL\"'::jsonb WHERE key='app.root_url' AND value<>'\"$APP_URL\"'::jsonb RETURNING key" \
  | grep -q '^app.root_url$'; then
  compose --env-file "$APP_DIR/.env" -f "$COMPOSE_DIR/compose.yaml" restart listmonk
  wait_http "$PORT" "$MINUTES"
fi

if [ -f "$APP_DIR/credentials.txt" ]; then
  sed -i "s|$OLD_URL_RE|$APP_URL|g" "$APP_DIR/credentials.txt"
fi
step "Address changed from $OLD_DOMAIN to $APP_DOMAIN"
