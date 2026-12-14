#!/usr/bin/env bash
# Reproduz o PR #45 sem acessar o GitHub nem executar um merge.
set -euo pipefail
cd "$(dirname "$0")/.."
repo=repos/IgorGuariroba/agi
sha=1385f1b
pr=45

gh() {
    case "$*" in
        *'/actions/runs?'*) echo "$resposta" ;;
        *) echo "Comando inesperado: $*" >&2; return 1 ;;
    esac
}
export -f gh
verificar() {
    resposta=$(jq -cn --arg sha "$sha" --arg ci "$1" --arg fuzz "$2" '
      def run($nome; $evento; $resultado):
        {path: (".github/workflows/"+$nome+".yml"), event: $evento,
         head_sha: $sha, pull_requests: [{number:45}], conclusion:(if $resultado == "running" then null else $resultado end)};
      {workflow_runs: [
        run("ci"; "workflow_dispatch"; "success"),
        (run("ci"; "pull_request"; "success") | .head_sha = "anterior" | .id = 10),
        (run("fuzz"; "pull_request"; "success") | .pull_requests = [{number:46}] | .id = 11),
        run("fuzz"; "workflow_dispatch"; "success"),
        run("ci"; "pull_request"; $ci),
        run("fuzz"; "pull_request"; $fuzz)
      ]}')
    export resposta
    local status=0
    bash scripts/verificar_checks_release.sh "$repo" "$sha" "$pr" || status=$?
    if [[ $status != "$3" ]]; then
        echo "CI=$1 fuzz=$2: esperado $3, obtido $status" >&2
        exit 1
    fi
}
verificar action_required action_required 2
verificar success action_required 2
verificar failure success 1
verificar running success 2
verificar success failure 1
verificar success success 0
