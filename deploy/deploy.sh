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
  tar -xf - -C "$staging" compose.yml migrate-legacy.py
  echo 'Downloading the GitHub Docker artifact on the production server.'
  printf 'url = "%s"\n' "$artifact_url" | curl --config - --fail --silent --show-error \
    --connect-timeout 10 --max-time 240 --retry 2 --output "$staging/docker-artifact.zip"
  python3 - "$staging/docker-artifact.zip" "$staging/$docker_archive" "$docker_archive" <<'PYTHON'
import shutil
import sys
import zipfile

source, destination, entry = sys.argv[1:]
with zipfile.ZipFile(source) as archive, archive.open(entry) as image, open(destination, 'wb') as output:
    shutil.copyfileobj(image, output)
PYTHON
  (cd "$staging"; printf '%s  %s\n' "$artifact_sha256" "$docker_archive" | sha256sum --check --status)
else
  tar -xf - -C "$staging" compose.yml migrate-legacy.py "$docker_archive"
fi
docker load --input "$staging/$docker_archive"
docker image inspect "fingerbox-production-backend:$RELEASE_SHA" >/dev/null

candidate=$releases/$RELEASE_SHA
previous=$(readlink "$root/current" || true)
mkdir -p "$candidate"
for file in compose.yml migrate-legacy.py; do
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
  gateway_priority=$(docker inspect --format '{{(index .NetworkSettings.Networks "fingerbox-production_production").GwPriority}}' caddy)
  [[ $gateway_priority =~ ^-?[0-9]+$ ]]
  legacy_data=$(docker volume inspect --format '{{.Mountpoint}}' fingerbox-production_backend-data)
  install -d -m 700 "$root/legacy-backups"
  backup=$(mktemp -d "$root/legacy-backups/cutover.XXXXXX")
  # Pause the FingerBox route while the other site stays on the shared Caddy.
  docker network disconnect "$gateway_network" caddy
  gateway_paused=true
  if ! (
    (unset RELEASE_SHA PRODUCTION_HOST PRODUCTION_PORT PRODUCTION_PATH; compose "$previous" stop backend) &&
      up_backend &&
      (
        PYTHONUTF8=1 python3 "$candidate/migrate-legacy.py" "$legacy_data/db.sqlite" "$backup/db.sqlite" |
          docker exec -i postgres sh -c 'exec psql -X -q -v ON_ERROR_STOP=1 -U "$POSTGRES_USER" -d fingerbox'
      ) > "$backup/migration.log" 2>&1
  ); then
    echo 'Database cutover failed. Diagnostics are in the private backup directory on the server.' >&2
    restore_previous_backend
    exit 1
  fi
  # After the import, any restart or retry must serve the PostgreSQL database.
  publish_current
  previous=$candidate
  for filename in db.sqlite db.sqlite-wal db.sqlite-shm; do
    if [[ -f "$legacy_data/$filename" ]]; then
      mv -- "$legacy_data/$filename" "$backup/legacy-$filename"
    fi
  done
  resume_gateway
  echo 'Legacy database backed up and PostgreSQL data verified.'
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
