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


step "Updating the WordPress site address"
wp_sql() {
  compose --env-file "$APP_DIR/.env" -f "$COMPOSE_DIR/compose.yaml" exec -T -e MYSQL_PWD="$(envget DB_ROOT_PASSWORD)" db \
    mariadb -uroot wordpress -e "$1"
}
if wp_sql "SELECT 1 FROM wp_options LIMIT 1" >/dev/null 2>&1; then
  wp_sql "UPDATE wp_options SET option_value='$APP_URL' WHERE option_name IN ('siteurl','home');
UPDATE wp_posts SET post_content=REPLACE(post_content,'$OLD_URL','$APP_URL') WHERE post_content LIKE '%$OLD_URL%'"
else
  step "WordPress is not set up yet: nothing to update"
fi

if [ -f "$APP_DIR/credentials.txt" ]; then
  sed -i "s|$OLD_URL_RE|$APP_URL|g" "$APP_DIR/credentials.txt"
fi
step "Address changed from $OLD_DOMAIN to $APP_DOMAIN"
