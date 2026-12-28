"""Repeat native socket tests with a workspace load, or the old client on its own."""

import concurrent.futures
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time


FILTERS = {
    "nesso_host": "cli::socket::tests",
    "nesso": "window::tests::agents",
}
TEST_SECONDS = 40
LOAD_SECONDS = 15 * 60
PRINT = threading.Lock()


def build(host_only=False):
    command = [
        "cargo", "test", "--locked", "-p", "nesso-host",
        "--lib", "--no-run", "--message-format=json",
    ]
    expected = {"nesso_host"} if host_only else FILTERS.keys()
    if not host_only:
        command.extend(["-p", "nesso-app", "--bin", "nesso"])
    result = subprocess.run(command, stdout=subprocess.PIPE, timeout=1200)
    executables = {}
    for line in result.stdout.splitlines():
        event = json.loads(line)
        if event["reason"] == "compiler-message":
            print(event["message"]["rendered"] or "", end="", flush=True)
        elif event["reason"] == "compiler-artifact" and event["profile"]["test"]:
            name, path = event["target"]["name"], event["executable"]
            if name in expected and path:
                executables[name] = path
    result.check_returncode()
    if executables.keys() != expected:
        raise RuntimeError(f"Could not identify the native test executables: {executables}")
    return executables


def stop_tree(process):
    subprocess.run(
        ["taskkill", "/pid", str(process.pid), "/t", "/f"],
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=10,
    )
    if process.poll() is None:
        process.kill()
    process.wait(timeout=5)


def run_test(command, path, env, deadline, stop, timeout=None):
    end = time.monotonic() + timeout if timeout is not None else deadline
    # A test killed by the watchdog leaves files behind. Windows can reuse its PID.
    with tempfile.TemporaryDirectory(prefix="ns", ignore_cleanup_errors=True) as folder:
        env = dict(env, TEMP=folder, TMP=folder)
        with path.open("wb") as output:
            process = subprocess.Popen(command, stdout=output, stderr=subprocess.STDOUT, env=env)
            while True:
                try:
                    return "passed" if process.wait(timeout=1) == 0 else "failed"
                except subprocess.TimeoutExpired:
                    if time.monotonic() >= min(end, deadline) or stop.is_set():
                        stop_tree(process)
                        return "stopped" if stop.is_set() or deadline <= end else "hung"


def report(path, message):
    tail = path.read_text(encoding="utf-8", errors="replace").splitlines()[-120:]
    with PRINT:
        print(f"\n{message}: {path.name}\n" + "\n".join(tail), flush=True)


def phase(out, executables, names, repeats, lanes, background):
    stop = threading.Event()
    deadline = time.monotonic() + 31 * 60
    print(f"\n=== {out.name}: {repeats} repetitions, background load={background} ===", flush=True)

    def tests(name, executable, first):
        counts = {"passed": 0, "failed": 0, "hung": 0, "stopped": 0}
        env = dict(os.environ)
        if not background:
            env["NESSO_SOCKET_STUDY"] = "1"
        threads = "2" if background else "1"
        command = [executable, FILTERS[name], "--test-threads", threads, "--nocapture"]
        for repeat in range(first, repeats + 1, lanes):
            if time.monotonic() >= deadline:
                break
            log = out / f"{name}-{repeat:03}.log"
            status = run_test(command, log, env, deadline, stop, timeout=TEST_SECONDS)
            counts[status] += 1
            if status != "passed":
                report(log, f"{out.name} {name} repeat {repeat}: {status}")
            if repeat % 50 in range(lanes):
                with PRINT:
                    print(f"{out.name} {name} repeat {repeat}/{repeats}: {counts}", flush=True)
        return counts

    def load(name, executable):
        command = [executable, "--skip", FILTERS[name], "--test-threads", "2"]
        counts = {"passed": 0, "failed": 0, "hung": 0, "stopped": 0}
        while not stop.is_set() and time.monotonic() < deadline:
            repeat = sum(counts.values()) + 1
            log = out / f"load-{name}-{repeat:03}.log"
            status = run_test(command, log, os.environ, deadline, stop, timeout=LOAD_SECONDS)
            counts[status] += 1
            if status in ("failed", "hung"):
                report(log, f"{out.name} background {name} repeat {repeat}: {status}")
        return counts

    workers = lanes * len(names) + (len(executables) if background else 0)
    with concurrent.futures.ThreadPoolExecutor(max_workers=workers) as executor:
        loads = {
            name: executor.submit(load, name, exe)
            for name, exe in executables.items()
            if background
        }
        focused = {
            name: [executor.submit(tests, name, executables[name], first) for first in range(1, lanes + 1)]
            for name in names
        }
        try:
            results = {}
            for name, futures in focused.items():
                counts = [future.result() for future in futures]
                results[name] = {key: sum(lane[key] for lane in counts) for key in counts[0]}
        finally:
            stop.set()
        load_runs = {name: result.result() for name, result in loads.items()}
    summary = {"focused": results, "background": load_runs}
    print(f"{out.name}: {json.dumps(summary)}", flush=True)
    (out / "summary.json").write_text(json.dumps(summary, indent=2), encoding="utf-8")
    return results, load_runs


def build_old():
    # Reuse the instrumented shared handle and blocking read from the previous comparison.
    paths = [
        Path("crates/host/src/cli/socket.rs"),
        Path("crates/host/src/cli/socket/study.rs"),
        Path("crates/host/src/cli/socket/tests.rs"),
        Path("crates/app/src/window/tests/agents.rs"),
    ]
    original = {path: path.read_bytes() for path in paths}
    try:
        for path in paths:
            path.write_bytes(subprocess.check_output(["git", "show", f"397deae:{path.as_posix()}"]))
        return build()
    finally:
        for path, contents in original.items():
            path.write_bytes(contents)


def mixed_update():
    socket = Path("crates/host/src/cli/socket.rs")
    with tempfile.TemporaryDirectory(prefix="mixed-", dir=os.environ.get("RUNNER_TEMP")) as folder:
        updated = Path(folder) / "updated"
        shutil.copy2(build(host_only=True)["nesso_host"], updated)
        original = socket.read_bytes()
        try:
            socket.write_bytes(subprocess.check_output(["git", "show", f"26f7878:{socket}"]))
            old = build(host_only=True)["nesso_host"]
        finally:
            socket.write_bytes(original)
        command = [
            updated, "--ignored", "--nocapture",
            "an_updated_terminal_or_window_can_talk_to_a_peer_from_before",
        ]
        with subprocess.Popen(
            command, env=dict(os.environ, NESSO_STUDY_LEGACY_EXE=old), start_new_session=True,
        ) as process:
            try:
                status = process.wait(timeout=45)
            except subprocess.TimeoutExpired:
                os.killpg(process.pid, signal.SIGKILL)
                raise
        if status != 0:
            raise subprocess.CalledProcessError(status, command)


def main():
    mode, = sys.argv[1:]
    if mode == "mixed-update":
        mixed_update()
        return
    root = Path(os.environ["RUNNER_TEMP"]) / mode
    root.mkdir()
    print(f"Native Windows version: {sys.getwindowsversion()}", flush=True)
    if mode == "legacy-idle":
        results, _ = phase(root, build_old(), ["nesso"], 100, lanes=1, background=False)
        if sum(results["nesso"].values()) - results["nesso"]["stopped"] != 100:
            raise RuntimeError("The idle comparison did not finish all repetitions.")
    elif mode == "newline-loaded":
        results, load_runs = phase(root, build(), FILTERS, 300, lanes=2, background=True)
        if not all(group["passed"] == 300 for group in results.values()):
            raise RuntimeError("The newline protocol did not pass all repetitions.")
        if any(group["hung"] for group in load_runs.values()):
            raise RuntimeError("A background test suite hung under load.")
    else:
        raise ValueError(mode)


if __name__ == "__main__":
    main()
