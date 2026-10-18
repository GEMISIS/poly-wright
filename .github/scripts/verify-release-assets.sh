# Verify a downloaded release before its files are republished.
#
#   bash .github/scripts/verify-release-assets.sh DIR
#
# beta.yml, prod.yml and revert.yml each republish another release's files.
# This fails unless DIR holds a SHA256SUMS that lists every other file in it,
# and every file it lists matches. COMMIT_SHA is the one file allowed to go
# unlisted: alpha.yml writes it after the checksums.
#
# Checking only the files SHA256SUMS names is not enough on its own. An asset
# added to the release afterwards would be republished unverified next to
# them, which is why every file must be listed.
set -euo pipefail

dir=${1:?usage: verify-release-assets.sh DIR}
sums="$dir/SHA256SUMS"

if [ ! -f "$sums" ]; then
  echo "::error::no SHA256SUMS in $dir - refusing to republish unverified files."
  exit 1
fi

# `sha256sum` writes `<64 hex> <space or *><name>`. A file cannot carry its own
# checksum, so a SHA256SUMS line for SHA256SUMS itself is dropped.
self_line='^[0-9a-f]{64} [ *]SHA256SUMS$'
listed=$(grep -Ev "$self_line" "$sums" | sed -nE 's/^[0-9a-f]{64} [ *](.+)$/\1/p' || true)
if [ -z "$listed" ]; then
  echo "::error::$sums lists no files."
  exit 1
fi

files=$(find "$dir" -mindepth 1 -maxdepth 1 -type f)
unlisted=0
while IFS= read -r path; do
  name=${path##*/}
  case "$name" in
    '' | SHA256SUMS | COMMIT_SHA) continue ;;
  esac
  if ! grep -Fxq -- "$name" <<<"$listed"; then
    echo "::error::$name is in the release but not in its SHA256SUMS."
    unlisted=1
  fi
done <<<"$files"
if [ "$unlisted" -ne 0 ]; then
  exit 1
fi

# `--strict` fails on a malformed line instead of skipping it, so a mangled
# SHA256SUMS cannot pass by verifying only the lines that still parse.
(cd "$dir" && grep -Ev "$self_line" SHA256SUMS | sha256sum --strict -c -)
