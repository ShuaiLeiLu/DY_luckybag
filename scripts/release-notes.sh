#!/usr/bin/env bash
# Generates the Markdown body of a GitHub Release:
#   1. Release highlights (from workflow_dispatch input and/or CHANGELOG.md)
#   2. Change overview (commit count, affected modules, diff stats, compare link)
#   3. Categorized commit changelog since the previous release tag (with module badges)
#   4. Direct download tables for light and bundled archives across all platforms
#
# Usage:
#   scripts/release-notes.sh <tag> <version> [highlights-file] [dist-dir] > notes.md
# Environment:
#   GITHUB_SHA, GITHUB_REPOSITORY, GITHUB_SERVER_URL (set by GitHub Actions).
set -euo pipefail

tag=${1:?tag}
version=${2:?version}
highlights=${3:-}
dist_dir=${4:-}
head=${GITHUB_SHA:-$(git rev-parse HEAD)}
repo_url="${GITHUB_SERVER_URL:-https://github.com}/${GITHUB_REPOSITORY:-ShuaiLeiLu/DY_luckybag}"
changelog_file="CHANGELOG.md"

# Locate the previous release tag (supports both v* and legacy prod-* tags)
# reachable from the parent commit so re-running a release keeps the same range.
previous=""
if git rev-parse --verify --quiet "${head}^" >/dev/null 2>&1; then
  if prev_tag=$(git describe --tags --abbrev=0 --match 'v*' --match 'prod-*' "${head}^" 2>/dev/null); then
    previous="$prev_tag"
  fi
fi

if [[ -n "$previous" ]]; then
  range="${previous}..${head}"
  diff_range="${previous}..${head}"
else
  # No previous release tag exists (fresh release history).
  # Show up to the latest 25 non-merge commits.
  oldest=$(git rev-list --no-merges --max-count=25 "$head" | tail -n 1)
  if [[ -n "$oldest" ]] && git rev-parse --verify --quiet "${oldest}^" >/dev/null 2>&1; then
    range="${oldest}^..${head}"
  else
    range="$head"
  fi
  diff_range=""
fi

# Extract curated section from CHANGELOG.md (matches ## [version] or ## [vversion],
# falling back to ## [Unreleased] when no version section is present).
extract_changelog_section() {
  local file=$1
  local target_version=$2
  [[ -f "$file" ]] || return 0

  awk -v ver="$target_version" '
    function clean_body(buf,    s) {
      s = buf
      # Strip HTML comments (single-line or multi-line)
      while (match(s, /<!--([^-]|-[^-]|--[^>])*-->/)) {
        s = substr(s, 1, RSTART - 1) substr(s, RSTART + RLENGTH)
      }
      gsub(/^[[:space:]\n]+|[[:space:]\n]+$/, "", s)
      return s
    }
    /^##[[:space:]]+/ {
      if (capturing) {
        if (section_kind == "version") ver_buf = buf
        else if (section_kind == "unreleased") unrel_buf = buf
        capturing = 0
        buf = ""
      }
      heading = $0
      sub(/^##[[:space:]]+/, "", heading)
      # Match [0.1.291], [v0.1.291], 0.1.291, v0.1.291 (optionally followed by date/text)
      if (heading ~ ("^\\[?v?" ver "\\]?([[:space:]]|$|[-–—·(])")) {
        capturing = 1
        section_kind = "version"
        next
      }
      if (tolower(heading) ~ /^\[?unreleased\]?([[:space:]]|$)/) {
        capturing = 1
        section_kind = "unreleased"
        next
      }
      next
    }
    capturing {
      buf = buf $0 "\n"
    }
    END {
      if (capturing) {
        if (section_kind == "version") ver_buf = buf
        else if (section_kind == "unreleased") unrel_buf = buf
      }
      out = clean_body(ver_buf)
      if (out == "") out = clean_body(unrel_buf)
      if (out != "") print out
    }
  ' "$file"
}

map_scope_label() {
  local raw=${1,,}
  case "$raw" in
    desktop|rust-desktop|webview|host|native) printf '桌面端' ;;
    api|rust-api|backend|server|db|postgres) printf '后端' ;;
    ui|frontend|web|wasm|css|style) printf '界面' ;;
    collection|collect|ck|cookie*) printf '采集' ;;
    template|templates) printf '模板' ;;
    schedule|schedules) printf '定时' ;;
    backpack|gift|gifts) printf '背包' ;;
    report|reports|history|stat|stats) printf '统计' ;;
    browser|playwright|bitbrowser) printf '浏览器' ;;
    auth|login|account|settings) printf '账号与设置' ;;
    release|ci|build|deploy|packaging|workflow) printf '发布与构建' ;;
    docs|doc|arch|architecture|readme) printf '文档' ;;
    *) printf '%s' "$1" ;;
  esac
}

human_size() {
  local file=$1
  if [[ -z "$dist_dir" || ! -f "$dist_dir/$file" ]]; then
    printf '—'
    return 0
  fi
  local bytes
  bytes=$(wc -c < "$dist_dir/$file" | tr -d '[:space:]')
  awk -v b="$bytes" 'BEGIN {
    if (b >= 1073741824) printf "%.2f GiB", b / 1073741824;
    else if (b >= 1048576) printf "%.1f MiB", b / 1048576;
    else if (b >= 1024) printf "%.1f KiB", b / 1024;
    else printf "%d B", b;
  }'
}

declare -a breaking=() feat=() fix=() perf=() docs=() test_ci=() other=()
commit_count=0

while IFS=$'\t' read -r sha subject; do
  [[ -z "$sha" ]] && continue
  # Skip commits explicitly marked to be hidden from release notes
  if [[ "$subject" == *"[skip release-notes]"* ]]; then
    continue
  fi

  commit_count=$((commit_count + 1))
  lower=${subject,,}
  short_sha=${sha:0:7}

  # Parse optional conventional commit prefix: type(scope)!: description
  cc_type=""
  cc_scope=""
  cc_breaking=false
  text="$subject"

  cc_regex='^([a-zA-Z]+)(\(([^)]*)\))?(!)?:[[:space:]]*(.+)$'
  if [[ "$subject" =~ $cc_regex ]]; then
    cc_type=${BASH_REMATCH[1],,}
    cc_scope=${BASH_REMATCH[3]}
    [[ -n "${BASH_REMATCH[4]}" ]] && cc_breaking=true
    text=${BASH_REMATCH[5]}
  fi

  # Strip trailing [skip ci] noise from display text
  text=$(sed -E 's/[[:space:]]*\[skip ci\][[:space:]]*$//' <<<"$text")

  prefix=""
  if [[ -n "$cc_scope" ]]; then
    prefix="**$(map_scope_label "$cc_scope")**："
  fi
  line="- ${prefix}${text} ([\`${short_sha}\`](${repo_url}/commit/${sha}))"

  if $cc_breaking; then
    breaking+=("$line")
    continue
  fi

  if [[ -n "$cc_type" ]]; then
    case "$cc_type" in
      feat|feature) feat+=("$line") ;;
      fix|hotfix|bugfix) fix+=("$line") ;;
      perf|refactor|style|improve) perf+=("$line") ;;
      docs|doc) docs+=("$line") ;;
      test|tests|ci|build|chore|deploy|release) test_ci+=("$line") ;;
      *) other+=("$line") ;;
    esac
  else
    # Fallback heuristics for non-conventional commit messages
    case "$lower" in
      *regression*|*fixture*|*acceptance*|*contract\ check*|*unit\ test*|*workflow*|test*|cover*|ci*|build*|chore*)
        if [[ "$lower" == document* || "$lower" == docs* ]]; then
          docs+=("$line")
        else
          test_ci+=("$line")
        fi
        ;;
      document*|docs*|readme*|文档*)
        docs+=("$line")
        ;;
      feat*|add*|support*|introduce*|implement*|新增*|支持*)
        feat+=("$line")
        ;;
      fix*|hotfix*|修复*|resolve*|correct*)
        fix+=("$line")
        ;;
      perf*|refactor*|improve*|optimi*|harden*|stabilize*|restore*|align*|auto-retry*|honor*|优化*|重构*)
        perf+=("$line")
        ;;
      *)
        other+=("$line")
        ;;
    esac
  fi
done < <(git log --no-merges --format='%H%x09%s' "$range")

# Detect affected modules from changed file paths
declare -a modules=()
if [[ -n "$diff_range" ]]; then
  changed_files=$(git diff --name-only "$diff_range" 2>/dev/null || true)
else
  changed_files=$(git log --no-merges --name-only --format='' "$range" 2>/dev/null | sort -u || true)
fi

grep -q '^backend/rust-desktop/' <<<"$changed_files" && modules+=("桌面端")
grep -q '^backend/rust-api/' <<<"$changed_files" && modules+=("后端 API")
grep -q '^frontend/' <<<"$changed_files" && modules+=("前端界面")
grep -qE '^(\.github/|scripts/|deploy/|docker-compose\.yml)' <<<"$changed_files" && modules+=("构建与部署")
grep -qE '^(docs/|README\.md|CHANGELOG\.md)' <<<"$changed_files" && modules+=("文档")

join_by() {
  local sep=$1; shift
  (($# == 0)) && return 0
  printf '%s' "$1"; shift
  for item in "$@"; do printf '%s%s' "$sep" "$item"; done
}

module_summary=""
if ((${#modules[@]} > 0)); then
  module_summary=$(join_by ' · ' "${modules[@]}")
fi

diff_stat=""
if [[ -n "$diff_range" ]]; then
  diff_stat=$(git diff --shortstat "$diff_range" 2>/dev/null | sed -E 's/^[[:space:]]+//' || true)
fi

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

# 1. Highlights (manual workflow_dispatch highlights + CHANGELOG.md curated notes)
manual_highlights=""
if [[ -n "$highlights" && -s "$highlights" ]]; then
  manual_highlights=$(sed -E 's/[[:space:]]+$//' "$highlights")
fi

changelog_notes=$(extract_changelog_section "$changelog_file" "$version" || true)

if [[ -n "$manual_highlights" || -n "$changelog_notes" ]]; then
  printf '## 📌 本次更新重点\n\n'
  if [[ -n "$manual_highlights" ]]; then
    printf '%s\n\n' "$manual_highlights"
  fi
  if [[ -n "$changelog_notes" ]]; then
    printf '%s\n\n' "$changelog_notes"
  fi
fi

# 2. Change Overview
printf '## 📝 变更明细\n\n'
if ((commit_count == 0)); then
  printf '本次发布未包含新的代码提交（重新构建并发布）。\n\n'
else
  overview_parts=("共包含 **${commit_count}** 次提交")
  if [[ -n "$module_summary" ]]; then
    overview_parts+=("涉及模块：${module_summary}")
  fi
  if [[ -n "$previous" ]]; then
    overview_parts+=("对比上一版本：[${previous}...${tag}](${repo_url}/compare/${previous}...${tag})")
  fi
  printf '> %s\n' "$(join_by ' ｜ ' "${overview_parts[@]}")"
  if [[ -n "$diff_stat" ]]; then
    printf '> 代码变动：`%s`\n' "$diff_stat"
  fi
  printf '\n'

  user_facing=$((${#breaking[@]} + ${#feat[@]} + ${#fix[@]} + ${#perf[@]} + ${#other[@]}))
  internal_count=$((${#docs[@]} + ${#test_ci[@]}))

  ((${#breaking[@]} > 0)) && section '⚠️ 重要变更' "${breaking[@]}"
  ((${#feat[@]} > 0)) && section '✨ 新功能' "${feat[@]}"
  ((${#fix[@]} > 0)) && section '🐛 问题修复' "${fix[@]}"
  ((${#perf[@]} > 0)) && section '⚡ 优化与重构' "${perf[@]}"
  ((${#other[@]} > 0)) && section '🔧 其他变更' "${other[@]}"

  if ((internal_count > 0)); then
    if ((user_facing > 0)); then
      printf '<details>\n<summary>展开查看文档、测试与构建维护记录（%d 项）</summary>\n\n' "$internal_count"
      ((${#docs[@]} > 0)) && section '📖 文档更新' "${docs[@]}"
      ((${#test_ci[@]} > 0)) && section '🧪 测试与构建' "${test_ci[@]}"
      printf '</details>\n\n'
    else
      ((${#docs[@]} > 0)) && section '📖 文档更新' "${docs[@]}"
      ((${#test_ci[@]} > 0)) && section '🧪 测试与构建' "${test_ci[@]}"
    fi
  fi
fi

# 3. Download tables with direct links and actual archive sizes
dl_base="${repo_url}/releases/download/${tag}"
win_light="Zhisuan-${version}-Windows-x64.zip"
mac_arm_light="Zhisuan-${version}-macOS-arm64.zip"
mac_x64_light="Zhisuan-${version}-macOS-x64.zip"
linux_light="Zhisuan-${version}-Linux-x64.tar.gz"

win_bundled="Zhisuan-${version}-Windows-x64-bundled.zip"
mac_arm_bundled="Zhisuan-${version}-macOS-arm64-bundled.zip"
mac_x64_bundled="Zhisuan-${version}-macOS-x64-bundled.zip"
linux_bundled="Zhisuan-${version}-Linux-x64-bundled.tar.gz"

cat <<EOF
## 📦 客户端下载

### 标准轻量包（推荐）

体积小巧，首次使用内置浏览器任务时按需自动准备匹配的 Playwright 运行时，后续复用本地缓存。

| 平台 | 下载文件 | 大小 | 启动方式 |
| --- | --- | ---: | --- |
| Windows 10/11 (x64) | [\`${win_light}\`](${dl_base}/${win_light}) | $(human_size "$win_light") | 解压后双击 \`ZhisuanLocal.exe\` |
| macOS (Apple 芯片) | [\`${mac_arm_light}\`](${dl_base}/${mac_arm_light}) | $(human_size "$mac_arm_light") | 解压后打开 \`ZhisuanLocal.app\` |
| macOS (Intel) | [\`${mac_x64_light}\`](${dl_base}/${mac_x64_light}) | $(human_size "$mac_x64_light") | 解压后打开 \`ZhisuanLocal.app\` |
| Linux (x64) | [\`${linux_light}\`](${dl_base}/${linux_light}) | $(human_size "$linux_light") | 解压后运行 \`./zhisuan-local\` |

<details>
<summary>完整离线包（含 Playwright 驱动与 Chromium 运行时，适合离线/受限网络环境）</summary>

| 平台 | 下载文件 | 大小 |
| --- | --- | ---: |
| Windows 10/11 (x64) | [\`${win_bundled}\`](${dl_base}/${win_bundled}) | $(human_size "$win_bundled") |
| macOS (Apple 芯片) | [\`${mac_arm_bundled}\`](${dl_base}/${mac_arm_bundled}) | $(human_size "$mac_arm_bundled") |
| macOS (Intel) | [\`${mac_x64_bundled}\`](${dl_base}/${mac_x64_bundled}) | $(human_size "$mac_x64_bundled") |
| Linux (x64) | [\`${linux_bundled}\`](${dl_base}/${linux_bundled}) | $(human_size "$linux_bundled") |

</details>

### 校验与运行要求

- 校验文件：[\`SHA256SUMS.txt\`](${dl_base}/SHA256SUMS.txt) · 发布元信息：[\`production.txt\`](${dl_base}/production.txt)
- **Windows**：需要 Microsoft Edge WebView2 Runtime（Windows 11 默认内置）。
- **macOS**：解压后运行 \`ZhisuanLocal.app\`；如遇首次安全提示，请在「系统设置 → 隐私与安全性」中允许打开。
- **Linux**：需要 GTK 3、WebKitGTK 4.1 及 Chromium 系统依赖。
- 完整版本历史见 [CHANGELOG.md](${repo_url}/blob/${tag}/CHANGELOG.md)。
EOF
