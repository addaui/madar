#!/usr/bin/env bash
# Builds one commit of madar and runs it on your own server: a clean copy of the commit is built here, the image is sent over SSH, and
# the server saves its data, starts the new image, and goes back by itself if that does not get ready.
#
#   git config deploy.host my-server                  once: the SSH name of the server
#   git config deploy.dir  /srv/madar                once: the folder there, with .env, data/ and (for PostgreSQL) deploy.env
#   scripts/deploy.sh install                         once: every commit and merge on main deploys itself
#   scripts/deploy.sh [commit]                        by hand; HEAD without a commit
set -euo pipefail
name=madar
cd "$(dirname "$0")/.."
git=$(git rev-parse --path-format=absolute --git-common-dir)

if [[ ${1:-} == install ]]; then
  for hook in post-commit post-merge; do
    [[ ! -e $git/hooks/$hook ]] || grep -q 'scripts/deploy.sh' "$git/hooks/$hook" || { echo "$git/hooks/$hook is there already: nothing was changed" >&2; exit 1; }
    printf '#!/usr/bin/env bash\n# made by scripts/deploy.sh install\nexec "$(git rev-parse --show-toplevel)/scripts/deploy.sh" hook %s "$@"\n' "$hook" >"$git/hooks/$hook"
    chmod +x "$git/hooks/$hook"
  done
  echo "Commits and merges on main now deploy to $(git config deploy.host):$(git config deploy.dir)"
  exit
fi

done=$git/deployed
if [[ ${1:-} == hook ]]; then
  [[ $(git symbolic-ref -q HEAD) == refs/heads/main ]] || exit 0
  # a squash merge makes no commit yet; the commit that follows deploys
  [[ $2 != post-merge || ${3:-0} != 1 ]] || exit 0
  [[ $(cat "$done" 2>/dev/null) != "$(git rev-parse HEAD)" ]] || exit 0
  set -- HEAD
  # git tells a hook which repository it is in, and that would mislead git in every other folder
  root=$PWD; unset $(git rev-parse --local-env-vars); cd "$root"
fi
host=$(git config deploy.host) && dir=$(git config deploy.dir) || { echo "say where to: git config deploy.host and deploy.dir" >&2; exit 1; }
rev=$(git rev-parse --verify "${1:-HEAD}^{commit}")
exec 8>"$git/deploy.lock"; flock 8
trap 'echo "$name ${rev:0:7} was not deployed. Your commits are as they were. Try again with scripts/deploy.sh" >&2' ERR
export PATH="$HOME/.cargo/bin:$PATH"

# the build folder stays, so that only what changed is built again
build=${DEPLOY_BUILD:-$HOME/.cache/$name-deploy}; src=$build/$name
mkdir -p "$build"
if [[ -e $src/.git ]]; then git -C "$src" checkout -q --force --detach "$rev"; else git worktree prune; git worktree add -q --detach "$src" "$rev"; fi
# the web app takes packages from nuah-plugins, at the version this commit pins
pin=$(sed -nE 's#.*addaui/nuah-plugins", tag = "([^"]+)".*#\1#p' "$src/Cargo.toml" | head -1)
if [[ $(cat "$build/plugins-pin" 2>/dev/null) != "$pin" ]]; then
  rm -rf "$build/nuah-plugins"
  git clone -q -c advice.detachedHead=false --depth 1 --branch "$pin" https://github.com/addaui/nuah-plugins "$build/nuah-plugins"
  (cd "$build/nuah-plugins" && pnpm install --frozen-lockfile --prefer-offline >/dev/null)
  echo "$pin" >"$build/plugins-pin"
fi

echo "Building $name ${rev:0:7}..."
(cd "$src/web" && pnpm install --frozen-lockfile --prefer-offline >/dev/null && pnpm build) >"$build/web.log" 2>&1 &
web=$!
(cd "$src" && MADAR_COMMIT="$rev" CARGO_TARGET_DIR="$build/target" cargo build --release --locked -p "$name")
wait "$web" || { tail -30 "$build/web.log" >&2; false; }

out=$(mktemp -d); trap 'rm -rf -- "$out"' EXIT
mkdir "$out/faces"
strip -o "$out/$name" "$build/target/release/$name"
shell=$(cd "$src" && cargo metadata --locked --format-version 1 | python3 -c 'import json,sys; print(next(p["manifest_path"] for p in json.load(sys.stdin)["packages"] if p["name"]=="nuah-shell"))')
cp -r "$(dirname "$shell")/../../faces/nuah" "$out/faces/nuah"
cp -rL "$src/faces/madar" "$out/faces/madar"
test -f "$out/faces/madar/web-react/index.html"
cp "$src/deploy/server/Dockerfile" "$out/"

tag=${rev:0:7}-$(date -u +%Y%m%d%H%M%S)
echo "Sending $name:$tag to $host..."
tar -C "$out" -czf - . | ssh "$host" "docker build -q -t $name:$tag --label org.opencontainers.image.revision=$rev -" >/dev/null
sed "s/@tag@/$tag/" "$src/deploy/server/compose.yml" | ssh "$host" "umask 022; cat >$dir/compose.next.yml"
ssh "$host" "cd $dir && bash -s -- $name $tag" <"$src/deploy/server/activate.sh"
echo "$rev" >"$done"
