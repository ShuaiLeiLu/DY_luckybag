#!/usr/bin/env bash
# Writes the Markdown body of a GitHub Release: what changed since the previous
# production release, the client downloads of every platform, and how to install them.
#
# Usage: scripts/release-notes.sh <tag> <version> [highlights-file] > notes.md
# Environment: GITHUB_SHA, GITHUB_REPOSITORY, GITHUB_SERVER_URL (set by Actions).
set -euo pipefail

tag=${1:?tag}
version=${2:?version}
highlights=${3:-}
head=${GITHUB_SHA:-$(git rev-parse HEAD)}
repo_url="${GITHUB_SERVER_URL:-https://github.com}/${GITHUB_REPOSITORY:-ShuaiLeiLu/DY_luckybag}"

# The previous production release is the newest prod-* tag reachable from the parent
# commit, so re-running a release keeps the same range.
if previous=$(git describe --tags --abbrev=0 --match 'prod-*' "${head}^" 2>/dev/null); then
  range="${previous}..${head}"
else
  previous=""
  range="$(git rev-list --max-count=30 "$head" | tail -n 1)^..${head}"
  git rev-parse --verify --quiet "${range%%..*}" >/dev/null || range="$head"
fi

declare -a feat=() fix=() perf=() docs=() test=() other=()
while IFS=$'\t' read -r sha subject; do
  [[ -z "$sha" ]] && continue
  lower=${subject,,}
  # Strip a conventional-commit prefix such as "fix(desktop): ".
  text=$(sed -E 's/^[a-zA-Z]+(\([^)]*\))?!?:[[:space:]]*//' <<<"$subject")
  line="- ${text} ([\`${sha:0:7}\`](${repo_url}/commit/${sha}))"
  case "$lower" in
    feat*|add*|support*|introduce*|implement*|新增*|支持*) feat+=("$line") ;;
    fix*|hotfix*|修复*|resolve*|correct*) fix+=("$line") ;;
    perf*|refactor*|improve*|optimi*|harden*|stabilize*|restore*|align*|auto-retry*|honor*|run\ *|优化*|重构*) perf+=("$line") ;;
    docs*|doc:*|document*|readme*|文档*) docs+=("$line") ;;
    test*|cover*|ci*|build*|chore*) test+=("$line") ;;
    *) other+=("$line") ;;
  esac
done < <(git log --no-merges --format='%H%x09%s' "$range")

section() {
  local title=$1; shift
  (($# == 0)) && return 0
  printf '### %s\n\n' "$title"
  printf '%s\n' "$@"
  printf '\n'
}

cat <<EOF
## 智算 v${version}

EOF

if [[ -n "$highlights" && -s "$highlights" ]]; then
  printf '### 📌 更新重点\n\n'
  cat "$highlights"
  printf '\n\n'
fi

printf '## 📝 本次更新\n\n'
total=$((${#feat[@]} + ${#fix[@]} + ${#perf[@]} + ${#docs[@]} + ${#test[@]} + ${#other[@]}))
if ((total == 0)); then
  printf '本次发布没有新的代码提交（重新构建）。\n\n'
else
  section '✨ 新功能' "${feat[@]}"
  section '🐛 问题修复' "${fix[@]}"
  section '⚡ 优化与改进' "${perf[@]}"
  section '📖 文档' "${docs[@]}"
  section '🧪 测试与构建' "${test[@]}"
  section '🔧 其他' "${other[@]}"
fi
if [[ -n "$previous" ]]; then
  printf '完整变更：[%s...%s](%s/compare/%s...%s)\n\n' "$previous" "$tag" "$repo_url" "$previous" "$tag"
fi

cat <<EOF
## 📦 下载

| 平台 | 文件 | 说明 |
|---|---|---|
| Windows 10/11 (x64) | \`Zhisuan-${version}-Windows-x64.zip\` | 解压后双击 \`ZhisuanLocal.exe\` |
| macOS (Apple 芯片 M1/M2/M3/M4) | \`Zhisuan-${version}-macOS-arm64.zip\` | 解压后打开 \`ZhisuanLocal.app\` |
| macOS (Intel) | \`Zhisuan-${version}-macOS-x64.zip\` | 解压后打开 \`ZhisuanLocal.app\` |
| Linux (x64) | \`Zhisuan-${version}-Linux-x64.tar.gz\` | 解压后运行 \`./zhisuan-local\` |


Windows 需要 WebView2，Linux 需要 GTK 3、WebKitGTK 4.1 与 Chromium 系统依赖。macOS 请将应用解压后运行。首次使用任务浏览器会准备匹配的运行时；断网使用请选择 bundled 包。
EOF
