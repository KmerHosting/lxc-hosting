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


step "Updating the Open WebUI address in its settings"
if compose --env-file "$APP_DIR/.env" -f "$COMPOSE_DIR/compose.yaml" exec -T -e NEW_URL="$APP_URL" -e OLD_HOST="$OLD_DOMAIN" \
  open-webui python3 - <<'OPENWEBUIPY' | grep -q '^updated$'; then
import json, os, sqlite3, sys
from urllib.parse import urlparse
path = "/app/backend/data/webui.db"
if not os.path.exists(path):
    sys.exit(0)
db = sqlite3.connect(path)
try:
    row = db.execute("SELECT value FROM config WHERE key = 'webui.url'").fetchone()
except sqlite3.Error:
    sys.exit(0)
if row:
    url = json.loads(row[0]) if isinstance(row[0], str) else row[0]
    if isinstance(url, str) and urlparse(url).hostname == os.environ["OLD_HOST"]:
        db.execute("UPDATE config SET value = ? WHERE key = 'webui.url'", (json.dumps(os.environ["NEW_URL"]),))
        db.commit()
        print("updated")
OPENWEBUIPY
  compose --env-file "$APP_DIR/.env" -f "$COMPOSE_DIR/compose.yaml" restart open-webui
  wait_http "$PORT" "$MINUTES"
fi

if [ -f "$APP_DIR/credentials.txt" ]; then
  sed -i "s|$OLD_URL_RE|$APP_URL|g" "$APP_DIR/credentials.txt"
fi
step "Address changed from $OLD_DOMAIN to $APP_DOMAIN"
