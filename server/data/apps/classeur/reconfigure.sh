OLD_DOMAIN='kmh-old-domain.invalid'
OLD_URL="https://$OLD_DOMAIN"
# The old URL as a sed pattern (dots escaped).
OLD_URL_RE="$(printf '%s' "$OLD_URL" | sed 's/[.]/\\./g')"
[ -f "$APP_DIR/.installed" ] || fail "$SLUG is not installed on this server"
touch "$APP_DIR/.env"; chmod 600 "$APP_DIR/.env"
setenv APP_DOMAIN "$APP_DOMAIN"
setenv APP_URL "$APP_URL"

step "Updating the Classeur address"
if [ -f /etc/systemd/system/classeur.service ]; then
  sed -i "s|^Environment=CLASSEUR_URL=.*|Environment=CLASSEUR_URL=$APP_URL|" /etc/systemd/system/classeur.service
  systemctl daemon-reload
  systemctl restart classeur
elif [ -f /etc/init.d/classeur ]; then
  sed -i "s|CLASSEUR_URL=\"[^\"]*\"|CLASSEUR_URL=\"$APP_URL\"|" /etc/init.d/classeur
  rc-service classeur restart
else
  fail "The Classeur service is missing"
fi
if [ -f /opt/classeur/data/first-run.txt ]; then
  sed -i "s|$OLD_URL_RE|$APP_URL|g" /opt/classeur/data/first-run.txt
fi
wait_http "$PORT" "$MINUTES"


if [ -f "$APP_DIR/credentials.txt" ]; then
  sed -i "s|$OLD_URL_RE|$APP_URL|g" "$APP_DIR/credentials.txt"
fi
step "Address changed from $OLD_DOMAIN to $APP_DOMAIN"
