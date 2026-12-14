"""Windowed process data for hidden GPUI replay. Not displayed frames or game FPS."""
import argparse
import ctypes as ct
from ctypes import wintypes as wt
import json
import os
from pathlib import Path
from queue import Queue
import statistics
import subprocess
import threading
import time


class ProcessMemory(ct.Structure):
    _fields_ = [("size", wt.DWORD), ("faults", wt.DWORD)] + [
        (f, ct.c_size_t) for f in ("peak_ws", "ws", "peak_pool", "pool", "peak_np",
                                    "np", "pagefile", "peak_pagefile", "private")]


kernel = ct.WinDLL("kernel32", use_last_error=True)


def check(ok):
    if not ok:
        raise ct.WinError(ct.get_last_error())


def measure(handle):
    values = [ct.c_uint64() for _ in range(4)]
    check(kernel.GetProcessTimes(handle, *(ct.byref(v) for v in values)))
    mem = ProcessMemory()
    mem.size = ct.sizeof(mem)
    check(kernel.K32GetProcessMemoryInfo(handle, ct.byref(mem), mem.size))
    handles = wt.DWORD()
    check(kernel.GetProcessHandleCount(handle, ct.byref(handles)))
    return dict(wall=time.perf_counter_ns() / 1e6, cpu=(values[2].value + values[3].value) / 1e4,
                driver=time.process_time_ns() / 1e6, created=values[0].value, handles=handles.value,
                private=mem.private / 2**20, working=mem.ws / 2**20)


def summarize(points):
    first, last = points[0], points[-1]
    assert first["created"] == last["created"]
    return dict(samples=len(points), wallMs=round(last["wall"] - first["wall"], 1),
                cpuMs=last["cpu"] - first["cpu"], driverMs=last["driver"] - first["driver"],
                endHandles=last["handles"], endPrivateMiB=round(last["private"], 2),
                peakPrivateMiB=round(max(p["private"] for p in points), 2),
                endWorkingMiB=round(last["working"], 2))


def run(args):
    profile = args.profile
    output = args.output.resolve()
    output.mkdir()
    env = os.environ.copy()
    env.pop("YLMCL_CURSEFORGE_API_KEY", None)
    (output / "appdata").mkdir()
    env["APPDATA"] = str(output / "appdata")
    start = time.perf_counter_ns()
    proc = subprocess.Popen([args.binary.resolve(), "--ui-replay", f"agent-{profile}", output / "trace"],
                            stdin=subprocess.PIPE, stdout=subprocess.PIPE, encoding="utf8",
                            creationflags=subprocess.CREATE_NO_WINDOW, env=env)
    # Use the process handle from Popen. No lookup by image name or attachment.
    handle = wt.HANDLE(int(proc._handle))
    replies = Queue()
    sequence = 0

    def receive():
        for line in proc.stdout:
            replies.put(line)
        replies.put(None)

    def read():
        line = replies.get(timeout=20)
        if not line:
            raise RuntimeError("Replay exited.")
        return json.loads(line)

    def send(op, **fields):
        nonlocal sequence
        sequence += 1
        proc.stdin.write(json.dumps(dict(id=sequence, action=dict(op=op, **fields))) + "\n")
        proc.stdin.flush()
        response = read()
        if not response["ok"] or response["id"] != sequence:
            raise RuntimeError(response)
        return response["result"]

    def inspect():
        state = send("inspect", query="resource-lifecycle", limit=1)
        if state["active"] or state["pressed"]:
            raise RuntimeError("Unexpected activation or held pointer.")
        return state

    def idle():
        points = [measure(handle)]
        for _ in range(8):
            time.sleep(0.5)
            points.append(measure(handle))
        return summarize(points)

    def cycle():
        steps = ([("instance-library", "instances"), ("game-catalog", "catalog"),
                  ("center-jobs", "transfers"), ("window-preferences", "settings"), ("player", "home")]
                 if profile == "player" else [("suite-package", "operator"), ("escape", "operator")])
        for target, page in steps:
            before = time.perf_counter_ns()
            if target == "escape":
                send("press", key="escape")
            else:
                send("click", target=dict(by="id", id=target))
            if inspect()["page"] != page:
                raise RuntimeError(f"Expected {page}")
            if profile == "operator":
                send("wait_for", target=dict(by="id", id="activate-suite"),
                     absent=target == "escape", timeout_ms=2000)
            elapsed = (time.perf_counter_ns() - before) / 1e6
            send("pause", ms=225)
            yield dict(action=target, responseMs=round(elapsed, 2), sample=measure(handle))

    threading.Thread(target=receive, daemon=True).start()
    try:
        first = read()
        if first.get("event") != "ready" or first["protocol"] != 1:
            raise RuntimeError(first)
        ready = (time.perf_counter_ns() - start) / 1e6
        size = send("resize", width=args.width, height=args.height)
        if (size["width"], size["height"]) != (args.width, args.height):
            raise RuntimeError(size)
        send("pause", ms=850)
        initial = inspect()["resources"]
        before = idle()
        list(cycle())
        begin = measure(handle)
        events = [event for _ in range(args.cycles) for event in cycle()]
        active = summarize([begin] + [e["sample"] for e in events])
        final = inspect()["resources"]
        after = idle()
        report = dict(profile=profile, cycles=args.cycles, size=size, pid=proc.pid, initial=initial,
                      final=final, readyMs=round(ready, 2), idle=before, active=active, settled=after,
                      medianReplyMs=statistics.median(e["responseMs"] for e in events))
        send("close")
        if proc.wait(timeout=10):
            raise RuntimeError("GPUI failed to exit cleanly")
        (output / "measure.json").write_text(json.dumps(dict(**report, events=events), indent=2), encoding="utf8")
        print(profile, "CPU (ms)", before["cpuMs"], active["cpuMs"], after["cpuMs"],
              "private (MiB)", before["endPrivateMiB"], active["peakPrivateMiB"], after["endPrivateMiB"],
              "reply (ms)", report["medianReplyMs"])
    finally:
        proc.stdin.close()
        try:
            proc.wait(timeout=8)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()
        proc.stdout.close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("profile", choices=["player", "operator"])
    parser.add_argument("--width", type=int, default=1280)
    parser.add_argument("--height", type=int, default=820)
    parser.add_argument("--cycles", type=int, choices=range(1, 11), default=5)
    run(parser.parse_args())
