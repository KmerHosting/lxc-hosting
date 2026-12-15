
if command -v docker >/dev/null 2>&1 && [ -d "$COMPOSE_DIR" ]; then
  step "Removing containers, volumes and images"
  if [ -f "$COMPOSE_DIR/compose.yaml" ] && [ -f "$APP_DIR/.env" ]; then
    compose --env-file "$APP_DIR/.env" -f "$COMPOSE_DIR/compose.yaml" down -v --remove-orphans --rmi all || true
  else
    compose down -v --remove-orphans --rmi all || true
  fi
fi

cd /
rm -rf "$APP_DIR"
step "Uninstalled"
