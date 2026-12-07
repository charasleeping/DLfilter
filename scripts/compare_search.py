"""Compare release binaries on the same read-only catalogue with private caches."""

import argparse
import contextlib
import hashlib
import json
import os
from pathlib import Path
import platform
import socket
import sqlite3
import statistics
import subprocess
import tempfile
import time

import requests


@contextlib.contextmanager
def server(binary, folder, data, *, root=None, extra_env=None, resources=None):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    private_data = folder / "catalogue"
    private_data.mkdir(parents=True)
    for name in (
        "works.sqlite",
        "workformat.json",
        "genre_table.json",
        "genre_vectors.json",
        "genre_vectors.f32",
    ):
        (private_data / name).symlink_to(data / name)
    env = dict(
        os.environ,
        DLFILTER_ROOT=str(root or Path.cwd()),
        DLFILTER_HOST="127.0.0.1",
        DLFILTER_DATA_DIR=str(private_data),
        DLFILTER_CACHE_DIR=str(folder / "cache"),
        DLFILTER_PRESETS_DIR=str(folder / "presets"),
        DLFILTER_PORT=str(port),
    )
    env.update(extra_env or {})
    start = time.perf_counter()
    subprocess.run([binary, "prepare"], env=env, check=True, stdout=subprocess.DEVNULL)
    prepare = time.perf_counter() - start
    proc = subprocess.Popen([binary, "serve"], env=env, stdout=subprocess.DEVNULL)
    try:
        url = f"http://127.0.0.1:{port}"
        with requests.Session() as session:
            session.trust_env = False
            for _ in range(1200):
                if proc.poll() is not None:
                    raise RuntimeError("Server exited")
                try:
                    if session.get(url + "/api/info", timeout=1).ok:
                        break
                except requests.ConnectionError:
                    pass
                time.sleep(0.1)
            else:
                raise RuntimeError("Startup timeout")
            yield (
                session,
                url,
                proc.pid,
                prepare,
                sum(p.stat().st_size for p in (folder / "cache").iterdir()),
            )
    finally:
        proc.terminate()
        if hasattr(os, "wait4") and proc.returncode is None:
            _, status, usage = os.wait4(proc.pid, 0)
            proc.returncode = os.waitstatus_to_exitcode(status)
            if resources is not None:
                divisor = 1024**2 if platform.system() == "Darwin" else 1024
                resources["peak_rss_mib"] = usage.ru_maxrss / divisor
        else:
            proc.wait(timeout=30)


def compare(args):
    if args.samples < 1:
        raise ValueError("At least one sample is required")
    data = args.data.resolve()
    with contextlib.closing(
        sqlite3.connect((data / "works.sqlite").as_uri() + "?mode=ro", uri=True)
    ) as db:
        work_id, name = db.execute(
            "SELECT [index],name FROM maniax ORDER BY [index] LIMIT 1"
        ).fetchone()
        size = db.execute("SELECT COUNT(*) FROM maniax").fetchone()[0]
    workloads = dict(
        id=dict(q=work_id, field="id"),
        prefix=dict(q=work_id[:-2], field="id"),
        rare=dict(q=name, field="title"),
        medium=dict(q="RJ25", field="id"),
        dense=dict(q="RJ01", field="id"),
        mixed=dict(q="女 魔法少女"),
        short=dict(q="少女"),
        broad=dict(genres="001+002"),
        first_two=dict(genres="001+002"),
        browse={},
        deep=dict(genres="001+002", page=5),
    )
    labels = args.workloads.split(",")
    report = dict(
        platform=platform.platform(),
        machine=platform.machine(),
        catalogue_rows=size,
        samples=args.samples,
        params={k: workloads[k] for k in labels},
        runs={},
        processes={},
    )
    expected = {}
    with tempfile.TemporaryDirectory() as directory, contextlib.ExitStack() as stack:
        servers = {}
        for label, binary in [
            ("baseline", args.baseline),
            ("candidate", args.candidate),
        ]:
            metrics = {}
            servers[label] = stack.enter_context(
                server(
                    binary.resolve(), Path(directory) / label, data, resources=metrics
                )
            )
            _, _, _, prepare, index_bytes = servers[label]
            metrics.update(
                prepare_seconds=prepare,
                index_bytes=index_bytes,
                binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
            )
            report["processes"][label] = metrics
        for round_id in range(5):
            for label in list(servers)[:: 1 if round_id % 2 == 0 else -1]:
                sess, url, pid, _, _ = servers[label]
                for index, key in enumerate(labels):
                    cold, warm = [], []
                    for sample in range(args.samples):
                        # Valid absent reference, distinct rank cache key; identical candidate set.
                        params = dict(
                            ages="000",
                            rj_id=f"VJ{90000000 + round_id * 10000 + index * 1000 + sample}",
                            **workloads[key],
                        )
                        for times in (cold, warm):
                            start = time.perf_counter()
                            pages = (
                                (1, 2)
                                if key == "first_two"
                                else (params.get("page", 1),)
                            )
                            responses = [
                                sess.get(
                                    url + "/api/search",
                                    params={**params, "page": page},
                                    timeout=60,
                                )
                                for page in pages
                            ]
                            times.append((time.perf_counter() - start) * 1000)
                            for page, response in zip(pages, responses):
                                response.raise_for_status()
                                digest = hashlib.sha256(response.content).hexdigest()
                                if expected.setdefault((key, page), digest) != digest:
                                    raise ValueError(
                                        f"Result mismatch for {key} page {page}"
                                    )
                    for kind, times in [("cold", cold), ("warm", warm)]:
                        stats = dict(
                            median_ms=statistics.median(times),
                            p95_ms=sorted(times)[int(0.95 * (len(times) - 1))],
                        )
                        report["runs"].setdefault(label, {}).setdefault(
                            key + "_" + kind, []
                        ).append(stats)
                rss = int(subprocess.check_output(["ps", "-o", "rss=", "-p", str(pid)]))
                state = report["processes"][label]
                state["max_sampled_rss_kib"] = max(
                    rss, state.get("max_sampled_rss_kib", 0)
                )
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("baseline", "candidate", "output"):
        p.add_argument("--" + name, type=Path, required=True)
    p.add_argument("--data", type=Path, default=Path("database"))
    p.add_argument(
        "--workloads", default="id,prefix,rare,mixed,short,broad,deep,browse"
    )
    p.add_argument("--samples", type=int, default=30)
    compare(p.parse_args())
