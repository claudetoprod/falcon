"""Build Falcon and print the IFC worker path reported by Cargo."""

import json
from pathlib import Path
import subprocess
import sys


worker = None
with subprocess.Popen(
    ["cargo", "build", "--release", "-p", "falcon-app",
     "--message-format=json-render-diagnostics"],
    stdout=subprocess.PIPE,
) as cargo:
    for line in cargo.stdout:
        if not line.startswith(b"{"):
            sys.stderr.buffer.write(line)
            continue
        message = json.loads(line)
        if message["reason"] == "build-script-executed":
            worker = dict(message["env"]).get("FALCON_IFC_WORKER", worker)
        elif message["reason"] == "compiler-message":
            rendered = message["message"].get("rendered")
            if rendered:
                sys.stderr.buffer.write(rendered.encode())

    status = cargo.wait()
    if status:
        sys.exit(status)

if not worker:
    sys.exit("web-ifc sources are present, but Cargo did not report an IFC worker")
if not Path(worker).is_file():
    sys.exit(f"Cargo reported an IFC worker that does not exist: {worker}")
sys.stdout.buffer.write((worker + "\n").encode())
