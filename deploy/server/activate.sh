# Runs on the server, in the folder of the product (scripts/deploy.sh sends it there): activate.sh <name> <tag>
# Stops the product, saves its data in copies/<tag>, starts the new image, and puts everything back if that does not get ready.
set -euo pipefail
umask 077
name=$1 tag=$2 copy=$PWD/copies/$2
exec 9>.deploy.lock
flock 9
# for a database outside data/: PG_CONTAINER (the container it runs in) and PG_DB (its name)
[[ ! -f deploy.env ]] || . ./deploy.env

# as root in a container: the files in data/ belong to the product's own user
root() { docker run --rm --user 0 --network none -v "$PWD:/w" -w /w --entrypoint sh "$name:$tag" -euc "$1" </dev/null; }
pg() { docker exec -i "$PG_CONTAINER" sh -c 'c=$1; shift; exec "$c" -U "${POSTGRES_USER:-postgres}" "$@"' sh "$@"; }
get() { docker compose exec -T "$name" sh -c "curl -s -m3 -H 'Host: localhost' \"http://127.0.0.1:\${NUAH_LISTEN##*:}/$1\"" </dev/null 2>/dev/null; }
refused() { docker compose logs --no-log-prefix "$name" 2>/dev/null </dev/null | grep -q -- '--accept-release'; }
ready() {
  for _ in $(seq 240); do
    if [[ $set_up == yes ]]; then get readyz | grep -q '"ready":true' && return 0
    else docker compose exec -T "$name" "$name" healthcheck </dev/null 2>/dev/null && return 0; fi
    ! refused || return 2
    # it keeps falling over: no need to wait longer
    [[ $(docker inspect "$(docker compose ps -aq "$name")" --format "{{.RestartCount}}") -lt 5 ]] || return 1
    sleep 1
  done
  return 1
}

mkdir -p data copies
set_up=no
if root 'test -e data/nuah.json'; then set_up=yes
elif root '[ -n "$(ls -A data)" ]'; then echo "data/ holds something, but no nuah.json: nothing was done" >&2; exit 1
else root 'chown 10001 data'; fi
if [[ $set_up == yes && -z ${PG_CONTAINER:-} ]] && root 'grep -q "@nuah/db-postgres" data/nuah.json'; then
  echo "the database is PostgreSQL: put PG_CONTAINER and PG_DB in deploy.env, so that it can be saved first. Nothing was done" >&2; exit 1
fi
docker compose -f compose.next.yml config -q

back() {
  trap - ERR
  echo "$1: going back" >&2
  docker compose logs --no-log-prefix "$name" >"$copy/failed.log" 2>&1 </dev/null || :
  [[ -f $copy/compose.yml ]] || exit 1
  docker compose stop "$name" >/dev/null 2>&1 </dev/null || :
  if [[ -e $copy/saved ]]; then
    root "rm -rf data.failed; mv data data.failed; cp -a copies/$tag/data data"
    if [[ -n ${PG_CONTAINER:-} ]]; then
      pg psql -qd postgres -c "alter database \"$PG_DB\" rename to \"${PG_DB}_failed_${tag//-/_}\"" -c "create database \"$PG_DB\" owner \"${PG_OWNER:-$PG_DB}\"" </dev/null
      pg pg_restore --exit-on-error -d "$PG_DB" <"$copy/database.dump"
      echo "the database of the failed start is kept as ${PG_DB}_failed_${tag//-/_}" >&2
    fi
  fi
  cp "$copy/compose.yml" compose.yml
  docker compose up -d "$name" </dev/null
  for _ in $(seq 60); do docker compose exec -T "$name" "$name" healthcheck </dev/null 2>/dev/null && { echo "the version before runs again" >&2; exit 1; }; sleep 1; done
  echo "the version before does not answer: look at docker compose logs" >&2
  exit 1
}
mkdir "$copy"
trap 'back "a step failed"' ERR
[[ ! -f compose.yml ]] || { cp compose.yml "$copy/compose.yml"; docker compose stop "$name" </dev/null >/dev/null 2>&1; }

if [[ $set_up == yes ]]; then
  root "cp -a data copies/$tag/data"
  if [[ -n ${PG_CONTAINER:-} ]]; then
    pg pg_dump -Fc "$PG_DB" </dev/null >"$copy/database.dump"
    docker exec -i "$PG_CONTAINER" pg_restore -l <"$copy/database.dump" | grep 'TABLE DATA public nuah_docs' >/dev/null
  fi
  touch "$copy/saved"
fi
mv compose.next.yml compose.yml
docker compose up -d "$name" </dev/null 2>&1 | tail -1
state=0; ready || state=$?
if [[ $state == 2 ]]; then
  # the same version number with other content: Nuah starts it only when the operator says so, and deploying it is saying so
  docker compose stop "$name" >/dev/null 2>&1 </dev/null
  # (where stored data is at risk it first wants a backup that was tried out)
  one() { docker compose run --rm -T "$name" "$@" </dev/null >>"$copy/accepted.log" 2>&1; }
  one apply --accept-release --yes || {
    one backup /data/deploy.backup && one rehearse /data/deploy.backup && one apply --accept-release --yes || { tail -n 12 "$copy/accepted.log" >&2; false; }
    root 'rm -f data/deploy.backup'
  }
  docker compose up -d --force-recreate "$name" </dev/null 2>&1 | tail -1
  state=0; ready || state=$?
fi
[[ $state == 0 ]] || back "the new version did not get ready"
trap - ERR

# the last three copies and images stay
for old in $(ls -1 copies | sort -t- -k2 | head -n -3); do root "rm -rf 'copies/$old'"; docker image rm "$name:$old" >/dev/null 2>&1 || :; done
if [[ $set_up == yes ]]; then echo "$name:$tag is running"
else echo "$name:$tag is running and waits to be set up. The setup code: ssh here, then: cd $PWD && docker compose logs $name"; fi
