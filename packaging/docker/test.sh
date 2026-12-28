#!/usr/bin/env bash
# Starts an image and checks what a new user relies on: test.sh <image>
set -euo pipefail
image="$1" name="keyup-test-$$" port="${PORT:-17800}"
trap 'docker rm -f "$name" >/dev/null 2>&1; docker volume rm -f "$name" >/dev/null 2>&1' EXIT
start() { docker run -d --name "$name" -p "127.0.0.1:$port:7800" -v "$name:/data" "$image" >/dev/null; }
wait_up() {
  for _ in $(seq 60); do
    curl -fsS "http://127.0.0.1:$port/api/v1/info" >/dev/null 2>&1 && return
    sleep 1
  done
  docker logs "$name"
  echo "the server did not answer" >&2
  exit 1
}

start
wait_up
curl -fsS "http://127.0.0.1:$port/" | grep -q '<div id="app"' || { echo "no web app" >&2; exit 1; }
docker logs "$name" 2>&1 | grep -q 'Setup code' || { echo "no setup code in the log" >&2; exit 1; }
[ "$(docker exec "$name" id -u)" = 1000 ] || { echo "runs as root" >&2; exit 1; }
docker exec "$name" test -f /data/karaoke.db || { echo "no data in /data" >&2; exit 1; }

# The container is replaced when somebody updates; the data has to survive.
before="$(docker exec "$name" stat -c %i /data/karaoke.db)"
docker stop -t 20 "$name" >/dev/null
[ "$(docker inspect -f '{{.State.ExitCode}}' "$name")" = 0 ] || { docker logs --tail 20 "$name"; echo "did not stop cleanly" >&2; exit 1; }
docker rm "$name" >/dev/null
start
wait_up
[ "$(docker exec "$name" stat -c %i /data/karaoke.db)" = "$before" ] || { echo "the data was lost" >&2; exit 1; }
echo "ok: $(curl -fsS "http://127.0.0.1:$port/api/v1/info" | head -c 200)"
