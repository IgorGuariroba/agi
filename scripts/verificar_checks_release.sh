#!/usr/bin/env bash
# 0 = aprovados, 1 = falha, 2 = aguardando criação, aprovação ou execução.
set -euo pipefail
repo=$1
sha=$2
pr=$3
runs=$(gh api "$repo/actions/runs?event=pull_request&head_sha=$sha&per_page=100" |
    jq -er --arg sha "$sha" --argjson pr "$pr" '
      [.workflow_runs[] | select(.event == "pull_request" and .head_sha == $sha
        and any(.pull_requests[]; .number == $pr)) | {path, conclusion, id}]') || exit 1
status=0
for nome in ci fuzz; do
    resultado=$(jq -r --arg path ".github/workflows/$nome.yml" '
        map(select(.path == $path)) | max_by(.id) | .conclusion // "pendente"
    ' <<< "$runs")
    case "$resultado" in
        success) ;;
        action_required)
            echo "O início de $nome depende da aprovação das execuções no PR #$pr."
            status=2 ;;
        pendente) status=2 ;;
        *) echo "Falha em $nome no PR #$pr: $resultado" >&2; exit 1 ;;
    esac
done
exit "$status"
