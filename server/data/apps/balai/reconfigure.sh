OLD_DOMAIN='kmh-old-domain.invalid'
OLD_URL="https://$OLD_DOMAIN"
# The old URL as a sed pattern (dots escaped).
OLD_URL_RE="$(printf '%s' "$OLD_URL" | sed 's/[.]/\\./g')"
[ -f "$APP_DIR/.installed" ] || fail "$SLUG is not installed on this server"
touch "$APP_DIR/.env"; chmod 600 "$APP_DIR/.env"
setenv APP_DOMAIN "$APP_DOMAIN"
setenv APP_URL "$APP_URL"

step "Updating the Balai address"
if [ -f /etc/systemd/system/balai.service ]; then
  sed -i "s|^Environment=BALAI_URL=.*|Environment=BALAI_URL=$APP_URL|" /etc/systemd/system/balai.service
  systemctl daemon-reload
  systemctl restart balai
elif [ -f /etc/init.d/balai ]; then
  sed -i "s|BALAI_URL=\"[^\"]*\"|BALAI_URL=\"$APP_URL\"|" /etc/init.d/balai
  rc-service balai restart
else
  fail "The Balai service is missing"
fi
for file in /var/lib/balai/first-run.txt /opt/balai/data/first-run.txt; do
  if [ -f "$file" ]; then sed -i "s|$OLD_URL_RE|$APP_URL|g" "$file"; fi
done
wait_http "$PORT" "$MINUTES"


if [ -f "$APP_DIR/credentials.txt" ]; then
  sed -i "s|$OLD_URL_RE|$APP_URL|g" "$APP_DIR/credentials.txt"
fi
step "Address changed from $OLD_DOMAIN to $APP_DOMAIN"
