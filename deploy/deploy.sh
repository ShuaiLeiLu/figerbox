#!/usr/bin/env bash
set -Eeuo pipefail
umask 077

command_pattern='^deploy ([0-9a-f]{40}) ([0-9]{1,3}(\.[0-9]{1,3}){3}) ([0-9]{1,5})$'
if [[ ! ${SSH_ORIGINAL_COMMAND:-} =~ $command_pattern ]]; then
  echo 'Expected a deploy command with a commit SHA, production IP and HTTPS port.' >&2
  exit 2
fi
export RELEASE_SHA=${BASH_REMATCH[1]}
export PRODUCTION_HOST=${BASH_REMATCH[2]}
export PRODUCTION_PORT=${BASH_REMATCH[4]}

root=/opt/fingerbox
releases=$root/releases
mkdir -p "$releases"
exec 9>"$root/deploy.lock"
flock -w 120 9
staging=$(mktemp -d "$root/incoming.XXXXXX")
trap 'rm -rf -- "$staging"' EXIT

tar -xf - -C "$staging" compose.yml Caddyfile FingerBox-Docker-linux-amd64.tar.gz
docker load --input "$staging/FingerBox-Docker-linux-amd64.tar.gz"
docker image inspect "fingerbox-production-backend:$RELEASE_SHA" >/dev/null

candidate=$releases/$RELEASE_SHA
previous=$(readlink "$root/current" || true)
mkdir -p "$candidate"
for file in compose.yml Caddyfile; do
  if [[ -f "$candidate/$file" ]]; then
    cmp "$staging/$file" "$candidate/$file"
  else
    install -m 644 "$staging/$file" "$candidate/$file"
  fi
done
printf 'RELEASE_SHA=%s\nPRODUCTION_HOST=%s\nPRODUCTION_PORT=%s\n' \
  "$RELEASE_SHA" "$PRODUCTION_HOST" "$PRODUCTION_PORT" > "$candidate/release.env"

compose() {
  local release_dir=$1
  shift
  docker compose --project-name fingerbox-production \
    --env-file "$release_dir/release.env" --file "$release_dir/compose.yml" "$@"
}

check_https() {
  curl --noproxy '*' --fail --silent --show-error --max-time 6 \
    --resolve "$PRODUCTION_HOST:$PRODUCTION_PORT:127.0.0.1" "https://$PRODUCTION_HOST:$PRODUCTION_PORT/health" |
    grep -q '"service":"bitbrowser-lite-rust"'
}

compose "$candidate" config --quiet
if compose "$candidate" up --detach --wait --wait-timeout 60; then
  for attempt in {1..30}; do
    if check_https; then
      ln -s "$candidate" "$staging/current"
      mv -Tf "$staging/current" "$root/current"
      compose "$candidate" ps
      while IFS= read -r tag; do
        if [[ $tag =~ ^[0-9a-f]{40}$ && $tag != "$RELEASE_SHA" && $tag != "${previous##*/}" ]]; then
          docker image rm "fingerbox-production-backend:$tag" || true
        fi
      done < <(docker image ls --format '{{.Tag}}' fingerbox-production-backend)
      exit 0
    fi
    sleep 4
  done
fi

compose "$candidate" logs --tail 45 > "$root/failed-deployment.log" 2>&1 || true
compose "$candidate" ps --all >&2 || true
echo 'Deployment logs are available on the server in /opt/fingerbox/failed-deployment.log.' >&2
if [[ -n $previous && $previous != "$candidate" ]]; then
  echo "Restoring production release ${previous##*/}." >&2
  (unset RELEASE_SHA PRODUCTION_HOST PRODUCTION_PORT; compose "$previous" up --detach --wait --wait-timeout 60)
elif [[ -z $previous ]]; then
  compose "$candidate" down
fi
exit 1
