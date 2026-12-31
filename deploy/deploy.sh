#!/usr/bin/env bash
set -Eeuo pipefail
umask 077

command_pattern='^(deploy|deploy-artifact) ([0-9a-f]{40}) ([0-9]{1,3}(\.[0-9]{1,3}){3}) ([0-9]{1,5})( (/fingerbox))?$'
if [[ ! ${SSH_ORIGINAL_COMMAND:-} =~ $command_pattern ]]; then
  echo 'Expected a deploy command with a commit SHA, production IP, HTTPS port and optional API path.' >&2
  exit 2
fi
mode=${BASH_REMATCH[1]}
export RELEASE_SHA=${BASH_REMATCH[2]}
export PRODUCTION_HOST=${BASH_REMATCH[3]}
export PRODUCTION_PORT=${BASH_REMATCH[5]}
export PRODUCTION_PATH=${BASH_REMATCH[7]:-}

root=/opt/fingerbox
releases=$root/releases
mkdir -p "$releases"
exec 9>"$root/deploy.lock"
flock -w 120 9
staging=$(mktemp -d "$root/incoming.XXXXXX")
gateway_network=fingerbox-production_production
gateway_paused=false
gateway_priority=0

resume_gateway() {
  if [[ $gateway_paused == true ]]; then
    docker network connect --gw-priority "$gateway_priority" "$gateway_network" caddy || return
    gateway_paused=false
  fi
}

cleanup() {
  resume_gateway || true
  rm -rf -- "$staging"
}
trap cleanup EXIT

docker_archive=FingerBox-Docker-linux-amd64.tar.gz
if [[ $mode == deploy-artifact ]]; then
  IFS= read -r artifact_url
  IFS= read -r artifact_sha256
  if [[ ! $artifact_url =~ ^https://[a-z0-9]+\.blob\.core\.windows\.net/ ||
    $artifact_url == *\"* || $artifact_url == *\\* || ! $artifact_sha256 =~ ^[0-9a-f]{64}$ ]]; then
    echo 'Invalid GitHub artifact download metadata.' >&2
    exit 2
  fi
  tar -xf - -C "$staging" compose.yml
  echo 'Downloading the GitHub Docker artifact on the production server.'
  printf 'url = "%s"\n' "$artifact_url" | curl --config - --fail --silent --show-error \
    --connect-timeout 10 --max-time 240 --retry 2 --output "$staging/docker-artifact.zip"
  unzip -p "$staging/docker-artifact.zip" "$docker_archive" > "$staging/$docker_archive"
  (cd "$staging"; printf '%s  %s\n' "$artifact_sha256" "$docker_archive" | sha256sum --check --status)
else
  tar -xf - -C "$staging" compose.yml "$docker_archive"
fi
docker load --input "$staging/$docker_archive"
docker image inspect "fingerbox-production-backend:$RELEASE_SHA" >/dev/null

candidate=$releases/$RELEASE_SHA
previous=$(readlink "$root/current" || true)
mkdir -p "$candidate"
for file in compose.yml; do
  if [[ -f "$candidate/$file" ]]; then
    cmp "$staging/$file" "$candidate/$file"
  else
    install -m 644 "$staging/$file" "$candidate/$file"
  fi
done
printf 'RELEASE_SHA=%s\nPRODUCTION_HOST=%s\nPRODUCTION_PORT=%s\nPRODUCTION_PATH=%s\n' \
  "$RELEASE_SHA" "$PRODUCTION_HOST" "$PRODUCTION_PORT" "$PRODUCTION_PATH" > "$candidate/release.env"

compose() {
  local release_dir=$1
  shift
  docker compose --project-name fingerbox-production \
    --env-file "$release_dir/release.env" --file "$release_dir/compose.yml" "$@"
}

check_https() {
  curl --noproxy '*' --fail --silent --show-error --max-time 6 \
    --resolve "$PRODUCTION_HOST:$PRODUCTION_PORT:127.0.0.1" "https://$PRODUCTION_HOST:$PRODUCTION_PORT$PRODUCTION_PATH/health" |
    grep -q '"service":"bitbrowser-lite-rust"'
}

publish_current() {
  ln -s "$candidate" "$staging/current"
  mv -Tf "$staging/current" "$root/current"
}

restore_previous_backend() {
  (unset RELEASE_SHA PRODUCTION_HOST PRODUCTION_PORT PRODUCTION_PATH
    compose "$previous" up --detach --no-deps --wait --wait-timeout 60 backend)
}

up_backend() {
  compose "$candidate" up --detach --no-deps --wait --wait-timeout 60 backend
}

compose "$candidate" config --quiet
if [[ -n $previous ]] && ! grep -Eq '^[[:space:]]*BIT_DATABASE_URL(_FILE)?:' "$previous/compose.yml"; then
  echo 'Legacy SQLite cutover is retired; run `cargo run -p xtask -- migrate-legacy` if migrating an older SQLite database.' >&2
  exit 1
fi

if up_backend; then
  for attempt in {1..30}; do
    if check_https; then
      publish_current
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
  restore_previous_backend
elif [[ -z $previous ]]; then
  compose "$candidate" stop backend
fi
exit 1
