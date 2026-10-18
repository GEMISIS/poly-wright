# What the stable channel has shipped, and which builds a revert ruled out.
# Shared by prod.yml and revert.yml. Source it from a bash step that has the
# whole history and every tag checked out (`fetch-depth: 0`) and GH_TOKEN set:
#
#   . .github/scripts/stable-channel.sh
#
# A revert leaves a durable marker: an annotated tag `reverted-<tag>` on the
# commit it moved `latest` away from, where <tag> is that build's release tag
# (`vX.Y.Z`, or `vX.Y.Z+YYYYMMDD` for prod's same-version rebuild). The tag
# message says why, when and from which run. A build is reverted when a marker
# sits on its commit or names its version, and prod.yml will not deploy it
# again until the version is bumped or a run passes `force_redeploy_reverted`.
#
# Read the record with `git tag --list 'reverted-*' -n99`, or on GitHub's tag
# list. Deleting a marker lifts that revert.

# A stable release tag. Bracketed `.` and `+`, so `[[ =~ ]]` and `grep -E`
# read it the same way.
STABLE_TAG_RE='^v[0-9]+[.][0-9]+[.][0-9]+([+][0-9]{8})?$'

# The version a release tag names: v0.2.0+20261018 -> 0.2.0.
tag_version() {
  local version=${1#v}
  printf '%s\n' "${version%%+*}"
}

# The commit a local tag resolves to, or nothing.
tag_commit() {
  git rev-parse -q --verify "refs/tags/$1^{commit}" 2>/dev/null || true
}

# Every published, non-prerelease release with a stable tag, one per line.
# Fails when the API call does, whether or not the caller set pipefail. The
# channel releases (alpha, beta, latest) and drafts are left out by name and
# by flag.
stable_release_tags() {
  local listing
  listing=$(gh api --paginate "repos/$GITHUB_REPOSITORY/releases?per_page=100" \
    --jq '.[] | select((.draft or .prerelease) | not) | .tag_name') || return 1
  grep -E "$STABLE_TAG_RE" <<<"$listing" || true
}

# The markers that rule out the build at commit $1 with version $2, one per
# line. Nothing when no revert covers it; fails when git does, so a broken
# lookup never reads as "not reverted".
reverted_markers() {
  local sha=$1 version=$2 markers marker tag
  markers=$(git for-each-ref --format='%(refname:strip=2)' 'refs/tags/reverted-v*') || return 1
  while IFS= read -r marker; do
    tag=${marker#reverted-}
    if [ -z "$marker" ] || ! [[ $tag =~ $STABLE_TAG_RE ]]; then
      continue
    fi
    if [ "$(tag_commit "$marker")" = "$sha" ] || [ "$(tag_version "$tag")" = "$version" ]; then
      printf '%s\n' "$marker"
    fi
  done <<<"$markers"
}

# Whether release tag $1 sorts strictly before $2 in version order.
tag_older_than() {
  [ "$1" != "$2" ] && [ "$(printf '%s\n%s\n' "$1" "$2" | sort -V | head -n 1)" = "$1" ]
}

# `<tag> <commit>` of the newest stable release no marker rules out, newest
# by version order, or nothing when there is none. With $1, only a release
# older than tag $1 whose version differs from it, and with $2, only one
# whose commit is not $2: the release a revert away from $1 at $2 lands on.
newest_unreverted_release() {
  local below=${1:-} exclude=${2:-} listing tag sha version markers
  listing=$(stable_release_tags) || return 1
  while IFS= read -r tag; do
    [ -n "$tag" ] || continue
    sha=$(tag_commit "$tag")
    if [ -z "$sha" ]; then
      echo "::warning::Release $tag has no tag in this checkout; skipping it." >&2
      continue
    fi
    version=$(tag_version "$tag")
    if [ -n "$below" ]; then
      if [ "$version" = "$(tag_version "$below")" ] || ! tag_older_than "$tag" "$below"; then
        continue
      fi
    fi
    markers=$(reverted_markers "$sha" "$version") || return 1
    if [ "$sha" = "$exclude" ] || [ -n "$markers" ]; then
      continue
    fi
    printf '%s %s\n' "$tag" "$sha"
    return 0
  done <<<"$(printf '%s\n' "$listing" | sort -rV)"
}

# The newest stable release tag on commit $1, or nothing.
release_tag_at() {
  local sha=$1 listing tag
  listing=$(stable_release_tags) || return 1
  while IFS= read -r tag; do
    if [ -n "$tag" ] && [ "$(tag_commit "$tag")" = "$sha" ]; then
      printf '%s\n' "$tag"
      return 0
    fi
  done <<<"$(printf '%s\n' "$listing" | sort -rV)"
}
