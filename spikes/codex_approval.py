#!/usr/bin/env python3
"""Spike: Aprovação pendente bidirecional com o Codex via app-server (JSON-RPC em stdio).

Uso: codex_approval.py <allow|deny|interrupt> <dir-de-teste>
Variável HOLD=N segura a aprovação N segundos antes de responder.
"""
import json, os, subprocess, sys, time

mode, workdir = sys.argv[1], os.path.abspath(sys.argv[2])
hold = int(os.environ.get("HOLD", "0"))
os.makedirs(workdir, exist_ok=True)
target = os.path.join(workdir, "spike.txt")
if os.path.exists(target):
    os.remove(target)

p = subprocess.Popen(["codex", "app-server"], cwd=workdir, stdin=subprocess.PIPE,
                     stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, bufsize=1)
next_id, t0 = 0, time.time()

def send(obj):
    p.stdin.write(json.dumps(obj) + "\n"); p.stdin.flush()

def request(method, params):
    global next_id
    next_id += 1
    send({"jsonrpc": "2.0", "id": next_id, "method": method, "params": params})
    return next_id

def log(msg):
    print(f"[{time.time()-t0:5.1f}s] {msg}", flush=True)

pending = {}  # id -> method
pending[request("initialize", {"clientInfo": {"name": "agi-spike", "version": "0.1.0"}})] = "initialize"
thread_id = turn_id = None
deltas = decisions = 0
APPROVALS = {"item/fileChange/requestApproval", "item/commandExecution/requestApproval",
             "applyPatchApproval", "execCommandApproval", "item/permissions/requestApproval"}

for line in p.stdout:
    msg = json.loads(line)
    method = msg.get("method")
    if "id" in msg and method is None:  # resposta a pedido nosso
        kind = pending.pop(msg["id"], "?")
        if "error" in msg:
            log(f"ERRO {kind}: {msg['error']}"); break
        res = msg["result"]
        if kind == "initialize":
            send({"jsonrpc": "2.0", "method": "initialized"})
            pending[request("thread/start", {"cwd": workdir, "approvalPolicy": "untrusted",
                                             "sandbox": "read-only", "ephemeral": True})] = "thread/start"
        elif kind == "thread/start":
            thread_id = res["thread"]["id"]
            log(f"thread {thread_id}")
            pending[request("turn/start", {"threadId": thread_id, "input": [{"type": "text", "text":
                "Create a file named spike.txt in the current directory containing 'ok'. Then reply DONE."}]})] = "turn/start"
        elif kind == "turn/start":
            turn_id = res["turn"]["id"]
        continue
    if "id" in msg and method:  # pedido do servidor
        log(f"server request {method} params={json.dumps(msg['params'])[:160]}")
        if method in APPROVALS:
            decisions += 1
            if hold:
                time.sleep(hold)
            if mode == "interrupt":
                pending[request("turn/interrupt", {"threadId": thread_id, "turnId": turn_id})] = "turn/interrupt"
                continue
            legacy = method in ("applyPatchApproval", "execCommandApproval")
            dec = ("approved" if mode == "allow" else "denied") if legacy else ("accept" if mode == "allow" else "decline")
            send({"jsonrpc": "2.0", "id": msg["id"], "result": {"decision": dec}})
        else:
            send({"jsonrpc": "2.0", "id": msg["id"], "error": {"code": -32601, "message": "unsupported"}})
        continue
    # notificação
    if method and "delta" in method.lower():
        deltas += 1
        continue
    if method in ("turn/started", "turn/completed", "item/started", "item/completed",
                  "serverRequest/resolved", "error"):
        extra = ""
        if method == "item/completed":
            it = msg["params"].get("item", {})
            extra = f"{it.get('type')} {str(it.get('text') or it.get('status') or '')[:120]}"
        if method == "turn/completed":
            extra = json.dumps(msg["params"].get("turn", {}).get("status"))
        log(f"{method} {extra}")
    if method == "turn/completed":
        break

p.stdin.close(); p.terminate()
print(f"stream deltas={deltas} decisions={decisions} file_exists={os.path.exists(target)}")
