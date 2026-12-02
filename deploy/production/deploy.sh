#!/usr/bin/env bash
set -euo pipefail
umask 077

cd -- "$(dirname -- "$(realpath -- "$0")")"
if [[ ! ${SSH_ORIGINAL_COMMAND:-} =~ ^deploy\ ([1-9][0-9]{0,11})\ (sha256:[a-f0-9]{64})\ ([a-zA-Z0-9_-]+)(\ archive)?$ ]]; then
  echo 'Expected deploy <run number> <image digest> <registry user> [archive].' >&2
  exit 2
fi
run_number=${BASH_REMATCH[1]}
digest=${BASH_REMATCH[2]}
registry_user=${BASH_REMATCH[3]}
archive=${BASH_REMATCH[4]}

exec 9>deploy.lock
flock -w 120 9
source ./.env

previous_digest=''
if [[ -f deployed ]]; then
  read -r previous_run previous_digest < deployed
  if (( run_number < previous_run )); then
    echo "Run $previous_run is already deployed. Refusing older run $run_number." >&2
    exit 1
  fi
fi

export API_IMAGE="$IMAGE_REPOSITORY@$digest"
export DOCKER_CONFIG
DOCKER_CONFIG=$(mktemp -d)
trap 'rm -f "$DOCKER_CONFIG/config.json"; rmdir "$DOCKER_CONFIG"' EXIT
IFS= read -r registry_token
if [[ -n $archive ]]; then
  docker image load --quiet
  docker image inspect "$API_IMAGE" >/dev/null
fi
printf '%s\n' "$registry_token" | docker login ghcr.io --username "$registry_user" --password-stdin
unset registry_token

compose() {
  docker compose --env-file .env -f compose.yml "$@"
}

check_https() {
  curl --noproxy '*' --silent --show-error --fail --max-time 5 \
    --retry 12 --retry-delay 5 --retry-all-errors \
    --connect-to "$API_HOST:443:127.0.0.1:443" "https://$API_HOST/health"
}

pulled=false
for delay in 0 5 15; do
  sleep "$delay"
  if compose pull --policy missing --quiet; then
    pulled=true
    break
  fi
done
[[ "$pulled" == true ]]
if ! compose up -d --no-build --pull never --wait --wait-timeout 120 || ! check_https; then
  if [[ -n $previous_digest && $previous_digest != "$digest" ]]; then
    echo 'Deployment failed. Restoring the previous API image.' >&2
    API_IMAGE="$IMAGE_REPOSITORY@$previous_digest" \
      compose up -d --no-build --pull never --no-deps --wait --wait-timeout 120 api
  fi
  exit 1
fi
printf '%s %s\n' "$run_number" "$digest" > deployed.next
mv -f deployed.next deployed
