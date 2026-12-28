"""Temporary comparison of the two socket handles, with a concurrent workspace test load."""

import concurrent.futures
import json
import os
from pathlib import Path
import subprocess
import sys
import threading
import time


SOCKET = Path("crates/host/src/cli/socket.rs")
FILTERS = {
    "nesso_host": "cli::socket::tests",
    "nesso": "window::tests::agents",
}
REPEATS = 100
PHASE_SECONDS = 12 * 60
TEST_SECONDS = 40
PRINT = threading.Lock()


def build():
    command = [
        "cargo", "test", "--locked", "-p", "nesso-host", "-p", "nesso-app",
        "--lib", "--bin", "nesso", "--no-run", "--message-format=json",
    ]
    result = subprocess.run(command, stdout=subprocess.PIPE, timeout=1200)
    executables = {}
    for line in result.stdout.splitlines():
        event = json.loads(line)
        if event["reason"] == "compiler-message":
            print(event["message"]["rendered"] or "", end="", flush=True)
        elif event["reason"] == "compiler-artifact" and event["profile"]["test"]:
            name, path = event["target"]["name"], event["executable"]
            if name in FILTERS and path:
                executables[name] = path
    result.check_returncode()
    if executables.keys() != FILTERS.keys():
        raise RuntimeError(f"Could not identify both native test executables: {executables}")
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


def phase(root, label, executables, nonblocking=False, skip_shutdown=False):
    out = root / label
    out.mkdir()
    stop = threading.Event()
    deadline = time.monotonic() + PHASE_SECONDS
    print(f"\n=== {label}: {REPEATS} repetitions per group, with app and host load ===", flush=True)

    def tests(name, executable, first):
        counts = {"passed": 0, "failed": 0, "hung": 0, "stopped": 0}
        env = dict(os.environ, NESSO_SOCKET_STUDY="1")
        if nonblocking:
            env["NESSO_SOCKET_STUDY_NONBLOCKING"] = "1"
        if skip_shutdown:
            env["NESSO_SOCKET_STUDY_SKIP_SHUTDOWN"] = "1"
        command = [executable, FILTERS[name], "--test-threads", "2", "--nocapture"]
        for repeat in range(first, REPEATS + 1, 2):
            if time.monotonic() >= deadline:
                break
            log = out / f"{name}-{repeat:03}.log"
            status = run_test(command, log, env, deadline, stop, timeout=TEST_SECONDS)
            counts[status] += 1
            if status != "passed":
                reason = "did not exit before its deadline; last client/worker/window stages" if status == "hung" else status
                report(log, f"{label} {name} repeat {repeat}: {reason}")
            if repeat in (49, 50, 99, 100):
                with PRINT:
                    print(f"{label} {name} repeat {repeat}/{REPEATS}: {counts}", flush=True)
        return counts

    def load(name, executable):
        command = [executable, "--skip", FILTERS[name], "--test-threads", "2"]
        repeat = 0
        while not stop.is_set() and time.monotonic() < deadline:
            repeat += 1
            log = out / f"load-{name}-{repeat:03}.log"
            status = run_test(command, log, os.environ, deadline, stop)
            if status in ("failed", "hung"):
                report(log, f"{label} background {name} repeat {repeat}: {status}")
        return repeat

    with concurrent.futures.ThreadPoolExecutor(max_workers=6) as executor:
        loads = {name: executor.submit(load, name, exe) for name, exe in executables.items()}
        focused = {
            name: [executor.submit(tests, name, exe, first) for first in (1, 2)]
            for name, exe in executables.items()
        }
        try:
            results = {}
            for name, lanes in focused.items():
                odd, even = (lane.result() for lane in lanes)
                results[name] = {key: count + even[key] for key, count in odd.items()}
        finally:
            stop.set()
        load_runs = {name: result.result() for name, result in loads.items()}
    summary = {"focused": results, "background_starts": load_runs}
    print(f"{label}: {json.dumps(summary)}", flush=True)
    (out / "summary.json").write_text(json.dumps(summary, indent=2), encoding="utf-8")
    return results


def duplicated_source(source):
    """Reverse d6a37d2 on the instrumented file, keeping the same trace points."""
    for shared, duplicated in (
        ("sync::{\n        Arc,\n        mpsc::{Receiver, Sender, channel},\n    },",
         "sync::mpsc::{Receiver, Sender, channel},"),
        ("    let stream = Arc::new(stream);\n", ""),
        ("BufReader::new(stream.as_ref())", "BufReader::new(&stream)"),
        ("            let waiting = Waiting {",
         "            let stream = stream.try_clone()?;\n            let waiting = Waiting {"),
        ("stream: Arc::clone(&stream),", "stream,"),
        ("stream.as_ref().write_all", "(&stream).write_all"),
        ("stream: Arc<UnixStream>,", "stream: UnixStream,"),
        ("let mut stream = self.stream.as_ref();", "let stream = &mut self.stream;"),
    ):
        if source.count(shared) != 1:
            raise RuntimeError(f"Cannot reconstruct the pre-Arc variant at {shared!r}")
        source = source.replace(shared, duplicated)
    return source


def main():
    root = Path(os.environ["RUNNER_TEMP"]) / "nesso-socket-study"
    root.mkdir()
    print(f"Native Windows version: {sys.getwindowsversion()}", flush=True)
    original = SOCKET.read_bytes()
    try:
        base = duplicated_source(SOCKET.read_text(encoding="utf-8"))
        SOCKET.write_text(base, encoding="utf-8")
        duplicated = phase(root, "duplicated-shutdown", build())
    finally:
        SOCKET.write_bytes(original)
    shared = build()
    shared_blocking = phase(root, "shared-blocking-shutdown", shared)
    with_shutdown = phase(root, "shared-nonblocking-shutdown", shared, nonblocking=True)
    without_shutdown = phase(
        root, "shared-nonblocking-close-only", shared, nonblocking=True, skip_shutdown=True,
    )

    for label, results in (("duplicated", duplicated), ("shared blocking", shared_blocking)):
        if not all(sum(group.values()) - group["stopped"] == REPEATS for group in results.values()):
            raise RuntimeError(f"{label} did not finish all repetitions.")
    for label, results in (
        ("shared nonblocking with shutdown", with_shutdown),
        ("shared nonblocking close only", without_shutdown),
    ):
        if not all(group["passed"] == REPEATS for group in results.values()):
            raise RuntimeError(f"{label} did not pass all repetitions.")


if __name__ == "__main__":
    main()
