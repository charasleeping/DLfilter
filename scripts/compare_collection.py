"""Offline title collection comparison; each server gets its own cache and helper."""

import argparse
import contextlib
import json
from pathlib import Path
import platform
import sqlite3
import subprocess
import sys
import tempfile
import time

from compare_search import server


def measure(sess, url, first_call, pid):
    def status():
        r = sess.get(url + "/api/setup/status", timeout=5)
        r.raise_for_status()
        return r.json()

    headers = {"x-dlfilter-token": status()["token"], "Origin": url}

    def post(path, **kwargs):
        r = sess.post(
            url + "/api/setup/titles" + path, headers=headers, timeout=10, **kwargs
        )
        r.raise_for_status()

    old_total = sess.get(
        url + "/api/search", params={"q": "benchtranslation", "ages": "000"}
    ).json()["total"]
    first_call.unlink(missing_ok=True)
    start = time.perf_counter()
    post("", json={"enabled": True, "languages": ["ENG"]})
    times = []
    visible = None
    first = None
    while time.perf_counter() - start < 40:
        before = time.perf_counter()
        r = sess.get(
            url + "/api/search",
            params={"q": "benchtranslation", "ages": "000"},
            timeout=10,
        )
        times.append((time.perf_counter() - before) * 1000)
        r.raise_for_status()
        if r.json()["total"] > old_total and visible is None:
            visible = time.perf_counter() - start
        job = status()["titles"]
        if job["done"] and first is None:
            first = time.perf_counter() - start
        if job["state"] == "error":
            raise RuntimeError(job)
        if job["done"] >= 8:
            break
        time.sleep(0.035)
    else:
        raise RuntimeError("Collection stalled")
    elapsed = time.perf_counter() - start
    post("/pause")
    deadline = time.monotonic() + 30
    while status()["titles"]["state"] == "running":
        if time.monotonic() > deadline:
            raise RuntimeError("Pause timed out")
        time.sleep(0.02)
    return dict(
        first_lookup_s=float(first_call.read_text()) - start,
        first_checkpoint_s=first,
        first_visible_s=visible,
        throughput=job["done"] / elapsed,
        search_p95_ms=sorted(times)[int(0.95 * (len(times) - 1))],
        requests=len(times),
        remaining_queue_on_start=job["total"],
        rss_kib=int(subprocess.check_output(["ps", "-o", "rss=", "-p", str(pid)])),
    )


def run(args):
    report = dict(platform=platform.platform(), runs={}, processes={})
    with tempfile.TemporaryDirectory() as tmp, contextlib.ExitStack() as stack:
        root = Path(tmp)
        for name in ("templates", "static"):
            (root / name).symlink_to(Path.cwd() / name, target_is_directory=True)
        scripts = root / "scripts"
        scripts.mkdir()
        (scripts / "title_helper.py").write_text(
            'import sys,json,time,os\nfrom pathlib import Path\nfirst=Path(os.environ["BENCH_FIRST_CALL"])\nfor line in sys.stdin:\n job=json.loads(line)\n if not first.exists(): first.write_text(str(time.perf_counter()))\n print(json.dumps({"title":"benchtranslation "+job["id"]}),flush=True)\n'
        )
        processes = {}
        for label, binary in [
            ("baseline", args.baseline),
            ("candidate", args.candidate),
        ]:
            folder = root / label
            metrics = {}
            first_call = folder / "first-call"
            sess, url, pid, prep, index = stack.enter_context(
                server(
                    binary.resolve(),
                    folder,
                    args.data.resolve(),
                    root=root,
                    resources=metrics,
                    extra_env={
                        "DLFILTER_TITLE_PYTHON": sys.executable,
                        "BENCH_FIRST_CALL": str(first_call),
                    },
                )
            )
            metrics.update(index_bytes=index, prepare_seconds=prep)
            report["processes"][label] = metrics
            processes[label] = sess, url, folder / "cache", pid, first_call
            report["runs"][label] = []
        for i in range(args.rounds):
            for label in list(processes)[:: 1 if i % 2 == 0 else -1]:
                sess, url, cache, pid, first_call = processes[label]
                for phase in ("fresh", "resume"):
                    result = measure(sess, url, first_call, pid)
                    result.update(round=i + 1, phase=phase)
                    report["runs"][label].append(result)
                status = sess.get(url + "/api/setup/status").json()
                r = sess.post(
                    url + "/api/setup/titles/terminate",
                    headers={"x-dlfilter-token": status["token"]},
                )
                r.raise_for_status()
                with contextlib.closing(sqlite3.connect(cache / "titles.sqlite")) as db:
                    assert (
                        db.execute("SELECT count(*) FROM collected_titles").fetchone()[
                            0
                        ]
                        == 0
                    )
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for key in ("baseline", "candidate", "output"):
        p.add_argument("--" + key, type=Path, required=True)
    p.add_argument("--data", type=Path, default=Path("database"))
    p.add_argument("--rounds", type=int, default=5)
    run(p.parse_args())
