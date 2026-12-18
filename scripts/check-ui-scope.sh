#!/usr/bin/env bash
# Read only the pinned Git objects, never the upstream working tree or branch tip.
set -euo pipefail
upstream=${1:?Usage: bash scripts/check-ui-scope.sh /path/to/EasySub2api [v0.0.89|v0.0.99|v0.0.101|v0.0.102|v0.0.103]}
root=$(cd "$(dirname "$0")/.." && pwd)
case "${2:-v0.0.89}" in
  v0.0.89) rev=385a7400af04b522122bcf9343009d8519955719 ;;
  v0.0.99) rev=773983343095b9a3a0449c9b4168f6985b906fb6 ;;
  v0.0.101) rev=37d52a216367b24a4891dc6ebee9a1a4f8973b3d ;;
  v0.0.102) rev=9b2d6c7965db0f596a8fbbe6386e4805162fe78a ;;
  v0.0.103) rev=895bbb145330b837e5bee817749dda7a13326dac ;;
  *) echo 'Expected a pinned release (v0.0.89, v0.0.99, v0.0.101, v0.0.102 or v0.0.103)' >&2; exit 2 ;;
esac
git -C "$upstream" cat-file -e "$rev^{commit}"

# Page/component bodies may change for compatibility. Their presence is only a
# structural check; route visibility and behavior require separate UI tests.
git -C "$upstream" ls-tree -rz --name-only "$rev" -- frontend/src/views frontend/src/components | (
  pages=0 components=0 missing=0
  while IFS= read -r -d '' path; do
    case "$path" in
      */__tests__/*) continue ;;
      frontend/src/components/account/GrokQuotaProbeCell.vue) printf "Retired provider component: %s\n" "$path"; continue ;;
      frontend/src/views/*.vue) pages=$((pages+1)) ;;
      frontend/src/components/*.vue) components=$((components+1)) ;;
      *) continue ;;
    esac
    path="${path%.vue}.tsx"
    if [[ ! -s "$root/$path" ]]; then
      printf 'Missing or empty: %s\n' "$path" >&2
      missing=$((missing+1))
    fi
  done
  printf 'Upstream: %d view files, %d component files; missing or empty: %d\n' "$pages" "$components" "$missing"
  (( pages > 0 && components > 0 && missing == 0 ))
)

review=0
for path in frontend/src/router/index.ts frontend/src/components/layout/AppSidebar.vue frontend/src/utils/featureFlags.ts; do
  expected=$(git -C "$upstream" rev-parse "$rev:$path")
  if [[ "$path" == *.vue ]]; then path="${path%.vue}.tsx"; fi
  actual=$(git hash-object --no-filters "$root/$path")
  if [[ $actual != "$expected" ]]; then
    printf 'Review route, menu or feature-flag changes: %s\n' "$path" >&2
    review=1
  fi
done
exit "$review"
