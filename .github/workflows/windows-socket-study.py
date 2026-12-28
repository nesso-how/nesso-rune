"""Repeat the native agent suite alone, using the same build and isolated data."""

import json
import os
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile
import time


def build():
    command = [
        "cargo", "test", "--locked", "-p", "nesso-app", "--bin", "nesso",
        "--no-run", "--message-format=json",
    ]
    build = subprocess.run(command, stdout=subprocess.PIPE, timeout=1200)
    tests = []
    for line in build.stdout.splitlines():
        event = json.loads(line)
        if event["reason"] == "compiler-message":
            print(event["message"]["rendered"] or "", end="", flush=True)
        if (
            event["reason"] == "compiler-artifact" and event["profile"]["test"]
            and event["target"]["name"] == "nesso" and event["executable"]
        ):
            tests.append(event["executable"])
    build.check_returncode()
    executable, = tests
    return executable


def main():
    output = Path(os.environ["RUNNER_TEMP"]) / "windows-agent-idle"
    output.mkdir()
    print(f"Native Windows version: {sys.getwindowsversion()}", flush=True)
    executable = build()
    command = [executable, "window::tests::agents", "--test-threads", "1", "--nocapture"]
    attempts = []
    for repeat in range(1, 301):
        log = output / f"nesso-{repeat:03}.log"
        with tempfile.TemporaryDirectory(
            dir=os.environ["RUNNER_TEMP"], prefix="ns", ignore_cleanup_errors=True,
        ) as directory, log.open("wb") as stream:
            env = dict(os.environ, NESSO_SOCKET_STUDY="1", TEMP=directory, TMP=directory)
            started = time.monotonic()
            with subprocess.Popen(command, env=env, stdout=stream, stderr=subprocess.STDOUT) as process:
                try:
                    status = "passed" if process.wait(timeout=120) == 0 else "failed"
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait(timeout=10)
                    status = "watchdog"
            elapsed = time.monotonic() - started
        attempts.append({"repeat": repeat, "status": status, "seconds": round(elapsed, 3)})
        if status != "passed":
            print(f"Repeat {repeat}: {status} in {elapsed:.2f} s ({log.name})", flush=True)
            tail = log.read_text(encoding="utf-8", errors="replace").splitlines()[-180:]
            print("\n".join(tail), flush=True)
        if status == "watchdog":
            break
        if repeat % 25 == 0:
            print(f"Finished {repeat}/300 attempts", flush=True)

    counts = {status: sum(it["status"] == status for it in attempts)
              for status in ("passed", "failed", "watchdog")}
    durations = [it["seconds"] for it in attempts if it["status"] == "passed"]
    timing = {"median": statistics.median(durations), "max": max(durations)} if durations else {}
    summary = {"counts": counts, "seconds_passed": timing, "attempts": attempts}
    (output / "summary.json").write_text(json.dumps(summary, indent=2), encoding="utf-8")
    print(f"Idle agents: {counts}; seconds for passed attempts: {timing}", flush=True)
    if counts["passed"] != 300:
        raise RuntimeError("The idle native agent suite did not pass all 300 attempts.")


if __name__ == "__main__":
    main()
