#!/usr/bin/env python3
"""Spike: Aprovação pendente bidirecional com o Claude Code via stream-json.

Uso: claude_approval.py <allow|deny|interrupt> <dir-de-teste>
Pede ao agente que crie spike.txt em <dir-de-teste>, intercepta o pedido de
ferramenta (control_request can_use_tool) e responde conforme o modo.
Imprime cada evento resumido e, no fim, se o arquivo existe.
"""
import json, os, subprocess, sys, time

mode, workdir = sys.argv[1], os.path.abspath(sys.argv[2])
os.makedirs(workdir, exist_ok=True)
target = os.path.join(workdir, "spike.txt")
if os.path.exists(target):
    os.remove(target)

p = subprocess.Popen(
    ["claude", "-p", "--input-format", "stream-json", "--output-format", "stream-json",
     "--verbose", "--include-partial-messages", "--model", "haiku",
     "--permission-mode", "manual", "--permission-prompt-tool", "stdio"],
    cwd=workdir, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
    text=True, bufsize=1)

def send(obj):
    p.stdin.write(json.dumps(obj) + "\n"); p.stdin.flush()

send({"type": "control_request", "request_id": "init-1", "request": {"subtype": "initialize"}})
send({"type": "user", "message": {"role": "user", "content":
      "Use the Write tool to create spike.txt in the current directory containing 'ok'. Then reply DONE."}})

deltas, decided, t0 = 0, 0, time.time()
for line in p.stdout:
    ev = json.loads(line)
    t = ev.get("type")
    if t == "stream_event":
        deltas += 1
        continue
    if t == "control_request":
        req = ev["request"]
        print(f"[{time.time()-t0:5.1f}s] control_request {req.get('subtype')} tool={req.get('tool_name')} id={ev['request_id']}")
        if req.get("subtype") == "can_use_tool":
            decided += 1
            if mode == "interrupt":
                send({"type": "control_request", "request_id": "int-1", "request": {"subtype": "interrupt"}})
                continue
            resp = ({"behavior": "allow", "updatedInput": req.get("input", {})} if mode == "allow"
                    else {"behavior": "deny", "message": "Recusado pelo usuário no spike."})
            send({"type": "control_response", "response": {
                "subtype": "success", "request_id": ev["request_id"], "response": resp}})
        continue
    summary = ev.get("subtype") or ""
    print(f"[{time.time()-t0:5.1f}s] {t} {summary}")
    if t == "result":
        print("   result:", str(ev.get("result"))[:200], "| session:", ev.get("session_id"))
        break

p.stdin.close(); p.terminate()
print(f"stream deltas={deltas} decisions={decided} file_exists={os.path.exists(target)}")
err = p.stderr.read()
if err.strip():
    print("stderr:", err[:500])
