
if command -v docker >/dev/null 2>&1; then
  ids="$(docker ps -aq --filter name=coolify)"
  [ -n "$ids" ] && docker rm -f $ids >/dev/null 2>&1 || true
  docker volume rm coolify-db coolify-redis >/dev/null 2>&1 || true
  docker network rm coolify >/dev/null 2>&1 || true
  docker image ls --format '{{.Repository}}:{{.Tag}}' | grep coollabsio | xargs -r docker rmi >/dev/null 2>&1 || true
fi
rm -rf /data/coolify

cd /
rm -rf "$APP_DIR"
step "Uninstalled"
