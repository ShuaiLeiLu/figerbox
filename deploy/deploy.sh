#!/usr/bin/env bash
set -Eeuo pipefail
umask 077

command_pattern='^(deploy|deploy-artifact) ([0-9a-f]{40}) ([0-9]{1,3}(\.[0-9]{1,3}){3}) ([0-9]{1,5})$'
if [[ ! ${SSH_ORIGINAL_COMMAND:-} =~ $command_pattern ]]; then
  echo 'Expected a deploy command with a commit SHA, production IP and HTTPS port.' >&2
  exit 2
fi
mode=${BASH_REMATCH[1]}
export RELEASE_SHA=${BASH_REMATCH[2]}
export PRODUCTION_HOST=${BASH_REMATCH[3]}
export PRODUCTION_PORT=${BASH_REMATCH[5]}

root=/opt/fingerbox
releases=$root/releases
mkdir -p "$releases"
exec 9>"$root/deploy.lock"
flock -w 120 9
staging=$(mktemp -d "$root/incoming.XXXXXX")
trap 'rm -rf -- "$staging"' EXIT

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
  tar -xf - -C "$staging" compose.yml "$docker_archive"
fi
docker load --input "$staging/$docker_archive"
docker image inspect "fingerbox-production-backend:$RELEASE_SHA" >/dev/null

candidate=$releases/$RELEASE_SHA
previous=$(readlink "$root/current" || true)
mkdir -p "$candidate"
if [[ -f "$candidate/compose.yml" ]]; then
  cmp "$staging/compose.yml" "$candidate/compose.yml"
else
  install -m 644 "$staging/compose.yml" "$candidate/compose.yml"
fi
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
if compose "$candidate" up --detach --no-deps --wait --wait-timeout 60 backend; then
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
  (unset RELEASE_SHA PRODUCTION_HOST PRODUCTION_PORT; compose "$previous" up --detach --no-deps --wait --wait-timeout 60 backend)
elif [[ -z $previous ]]; then
  compose "$candidate" stop backend
fi
exit 1
