#!/usr/bin/env python3

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
from datetime import datetime
from pathlib import Path
from typing import Any

ROOT_DIR = Path(__file__).resolve().parent.parent
OUTPUT_DIR = ROOT_DIR / "output"
LOG_DIR = OUTPUT_DIR / "logs"
HISTORY_DIR = OUTPUT_DIR / "metrics_history"
TEMPLATE_PATH = ROOT_DIR / "scripts" / "dashboard.html"

THRESHOLDS = {
    "max_lines": 300,
    "warn_lines": 450,
    "target_clippy_warnings": 0,
    "target_doc_coverage": 100,
    "target_coverage": 80,
}

FUNCTION_RE = re.compile(
    r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?(?:unsafe\s+)?fn\s+"
    r"(?P<name>[A-Za-z_][A-Za-z0-9_]*)\b(?:<[^>{}]+>)?\s*\("
)
MODULE_RE = re.compile(r"^\s*(?:pub\s+)?mod\s+[A-Za-z_][A-Za-z0-9_]*\s*\{")
CFG_TEST_RE = re.compile(r"^\s*#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]")
TEST_ATTR_RE = re.compile(r"^\s*#\s*\[\s*(?:[\w:]+::)?test\b")


def main() -> int:
    """Collect project quality metrics and generate the dashboard output files."""
    OUTPUT_DIR.mkdir(exist_ok=True)
    LOG_DIR.mkdir(exist_ok=True)
    HISTORY_DIR.mkdir(exist_ok=True)

    rust_files = collect_rust_files()
    file_lines = collect_file_lines(rust_files)
    documentation = collect_documentation_metrics(rust_files)
    rustfmt = collect_rustfmt_metrics()
    clippy = collect_clippy_metrics()
    tests = collect_test_metrics()
    coverage = collect_coverage_metrics()

    metrics = {
        "timestamp": datetime.now().astimezone().isoformat(timespec="seconds"),
        "project": {
            "name": "st-lines",
            "path": str(ROOT_DIR),
        },
        "file_lines": file_lines,
        "rustfmt": rustfmt,
        "clippy": clippy,
        "documentation": documentation,
        "tests": tests,
        "coverage": coverage,
        "logs": {
            "rustfmt": "logs/rustfmt.txt",
            "clippy": "logs/clippy.txt",
            "tests": "logs/tests.txt",
            "coverage": "logs/coverage.txt" if coverage["tool"] else None,
        },
        "thresholds": THRESHOLDS,
    }

    write_json(OUTPUT_DIR / "metrics.json", metrics)
    history_entries = update_history(metrics)
    write_json(OUTPUT_DIR / "metrics_history.json", history_entries)
    render_dashboard(metrics, history_entries)
    print_summary(metrics)
    return 0


def collect_rust_files() -> list[Path]:
    """Return all Rust source files that should be included in quality checks."""
    rust_files: list[Path] = []
    for folder_name in ("src", "tests", "examples", "benches"):
        folder = ROOT_DIR / folder_name
        if folder.exists():
            rust_files.extend(sorted(folder.rglob("*.rs")))
    return sorted(rust_files)


def collect_file_lines(rust_files: list[Path]) -> list[dict[str, Any]]:
    """Count physical lines for each Rust source file."""
    results = []
    for path in rust_files:
        with path.open("r", encoding="utf-8", errors="replace") as handle:
            lines = sum(1 for _ in handle)
        results.append(
            {
                "file": to_relative_path(path),
                "lines": lines,
            }
        )
    return sorted(results, key=lambda item: (-item["lines"], item["file"]))


def collect_documentation_metrics(rust_files: list[Path]) -> dict[str, Any]:
    """Measure documentation coverage for non-test Rust functions."""
    documented = 0
    undocumented = 0
    missing: list[dict[str, Any]] = []

    for path in rust_files:
        doc_count, undocumented_entries = inspect_file_documentation(path)
        documented += doc_count
        undocumented += len(undocumented_entries)
        missing.extend(undocumented_entries)

    total = documented + undocumented
    coverage_percent = round((documented / total) * 100, 1) if total else 100.0

    return {
        "documented_functions": documented,
        "undocumented_functions": undocumented,
        "total_functions": total,
        "coverage_percent": coverage_percent,
        "missing": missing,
    }


def inspect_file_documentation(path: Path) -> tuple[int, list[dict[str, Any]]]:
    """Return documented function count and undocumented function entries for one file."""
    lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
    brace_depth = 0
    test_module_depths: list[int] = []
    pending_cfg_test_module = False
    pending_test_function = False
    pending_doc_lines = 0
    documented = 0
    missing: list[dict[str, Any]] = []

    for line_number, line in enumerate(lines, start=1):
        while test_module_depths and brace_depth < test_module_depths[-1]:
            test_module_depths.pop()

        stripped = line.strip()
        start_depth = brace_depth

        if stripped.startswith("///"):
            pending_doc_lines += 1
            brace_depth = update_brace_depth(brace_depth, line)
            continue

        if stripped.startswith("#["):
            if CFG_TEST_RE.match(stripped):
                pending_cfg_test_module = True
            if TEST_ATTR_RE.match(stripped):
                pending_test_function = True
            brace_depth = update_brace_depth(brace_depth, line)
            continue

        if MODULE_RE.match(stripped) and pending_cfg_test_module:
            brace_depth = update_brace_depth(brace_depth, line)
            if brace_depth > start_depth:
                test_module_depths.append(brace_depth)
            pending_cfg_test_module = False
            pending_test_function = False
            pending_doc_lines = 0
            continue

        function_match = FUNCTION_RE.match(stripped)
        if function_match:
            if not test_module_depths and not pending_test_function:
                if pending_doc_lines > 0:
                    documented += 1
                else:
                    missing.append(
                        {
                            "file": to_relative_path(path),
                            "line": line_number,
                            "name": function_match.group("name"),
                        }
                    )
            pending_cfg_test_module = False
            pending_test_function = False
            pending_doc_lines = 0
            brace_depth = update_brace_depth(brace_depth, line)
            continue

        if stripped:
            pending_cfg_test_module = False
            pending_test_function = False
            pending_doc_lines = 0

        brace_depth = update_brace_depth(brace_depth, line)

    return documented, missing


def collect_rustfmt_metrics() -> dict[str, Any]:
    """Run rustfmt in check mode and return the result summary."""
    result = run_command(["cargo", "fmt", "--all", "--check"], LOG_DIR / "rustfmt.txt")
    return {
        "passed": result["exit_code"] == 0,
        "exit_code": result["exit_code"],
    }


def collect_clippy_metrics() -> dict[str, Any]:
    """Run Clippy and count warning lines from the command output."""
    result = run_command(
        ["cargo", "clippy", "--all-targets", "--all-features", "--message-format", "short"],
        LOG_DIR / "clippy.txt",
    )
    warnings = sum(1 for line in result["output"].splitlines() if re.search(r"(^|\s)warning:", line))
    return {
        "warnings": warnings,
        "exit_code": result["exit_code"],
        "passed": result["exit_code"] == 0 and warnings == 0,
    }


def collect_test_metrics() -> dict[str, Any]:
    """Run the Rust test suite and parse the aggregated test counts."""
    result = run_command(
        ["cargo", "test", "--all-targets", "--", "--color", "never"],
        LOG_DIR / "tests.txt",
    )

    passed = failed = ignored = 0
    pattern = re.compile(
        r"test result: .*?(\d+)\s+passed;\s+(\d+)\s+failed;\s+(\d+)\s+ignored;",
        re.IGNORECASE,
    )
    for match in pattern.finditer(result["output"]):
        passed += int(match.group(1))
        failed += int(match.group(2))
        ignored += int(match.group(3))

    return {
        "passed": passed,
        "failed": failed,
        "ignored": ignored,
        "exit_code": result["exit_code"],
        "passed_check": result["exit_code"] == 0 and failed == 0,
    }


def collect_coverage_metrics() -> dict[str, Any]:
    """Run an optional coverage tool when available."""
    coverage_log = LOG_DIR / "coverage.txt"

    if shutil.which("cargo-tarpaulin"):
        result = run_command(
            ["cargo", "tarpaulin", "--skip-clean"],
            coverage_log,
        )
        match = re.search(r"([\d.]+)% coverage", result["output"])
        return {
            "tool": "cargo-tarpaulin",
            "percent": float(match.group(1)) if match else None,
            "exit_code": result["exit_code"],
        }

    if coverage_log.exists():
        coverage_log.unlink()

    return {
        "tool": None,
        "percent": None,
        "exit_code": None,
    }


def run_command(command: list[str], log_path: Path) -> dict[str, Any]:
    """Run one external command and capture its combined output."""
    env = os.environ.copy()
    env["CARGO_TERM_COLOR"] = "never"

    completed = subprocess.run(
        command,
        cwd=ROOT_DIR,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        env=env,
        check=False,
    )

    output = completed.stdout
    if completed.stderr:
        output = f"{output}\n{completed.stderr}" if output else completed.stderr

    log_path.write_text(
        f"$ {' '.join(command)}\n\n{output}".rstrip() + "\n",
        encoding="utf-8",
    )

    return {
        "exit_code": completed.returncode,
        "output": output,
    }


def update_history(metrics: dict[str, Any]) -> list[dict[str, Any]]:
    """Store the full metrics snapshot and return the recent history summary."""
    timestamp_label = datetime.now().strftime("%Y%m%d_%H%M%S")
    history_file = HISTORY_DIR / f"metrics_{timestamp_label}.json"
    write_json(history_file, metrics)

    history_files = sorted(HISTORY_DIR.glob("metrics_*.json"), reverse=True)
    for obsolete in history_files[30:]:
        obsolete.unlink()

    recent_summaries: list[dict[str, Any]] = []
    for item in sorted(HISTORY_DIR.glob("metrics_*.json"))[-20:]:
        payload = json.loads(item.read_text(encoding="utf-8"))
        recent_summaries.append(
            {
                "timestamp": payload["timestamp"],
                "clippy_warnings": payload["clippy"]["warnings"],
                "files_over_limit": sum(
                    1 for entry in payload["file_lines"] if entry["lines"] > payload["thresholds"]["max_lines"]
                ),
                "doc_coverage": payload["documentation"]["coverage_percent"],
                "undocumented_functions": payload["documentation"]["undocumented_functions"],
                "tests_failed": payload["tests"]["failed"],
                "rustfmt_passed": payload["rustfmt"]["passed"],
            }
        )
    return recent_summaries


def render_dashboard(metrics: dict[str, Any], history_entries: list[dict[str, Any]]) -> None:
    """Render the dashboard template with embedded metrics data."""
    template = TEMPLATE_PATH.read_text(encoding="utf-8")
    rendered = (
        template.replace("__PROJECT_NAME__", "st-lines")
        .replace("__METRICS_JSON__", escape_script_json(metrics))
        .replace("__METRICS_HISTORY_JSON__", escape_script_json(history_entries))
    )
    (OUTPUT_DIR / "dashboard.html").write_text(rendered, encoding="utf-8")


def escape_script_json(payload: Any) -> str:
    """Serialize JSON for safe inline embedding inside a script block."""
    return json.dumps(payload, ensure_ascii=False).replace("</", "<\\/")


def write_json(path: Path, payload: Any) -> None:
    """Write JSON with stable formatting for dashboard consumption."""
    path.write_text(json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def print_summary(metrics: dict[str, Any]) -> None:
    """Print a concise terminal summary after dashboard generation completes."""
    over_limit = sum(1 for entry in metrics["file_lines"] if entry["lines"] > metrics["thresholds"]["max_lines"])
    print("")
    print("=== st-lines quality dashboard ===")
    print(f"Project: {ROOT_DIR}")
    print(f"Output : {OUTPUT_DIR / 'dashboard.html'}")
    print("")
    print(f"Rust files           : {len(metrics['file_lines'])}")
    print(f"Files over line limit: {over_limit}")
    print(f"Rustfmt              : {'PASS' if metrics['rustfmt']['passed'] else 'FAIL'}")
    print(f"Clippy warnings      : {metrics['clippy']['warnings']}")
    print(
        "Documentation        : "
        f"{metrics['documentation']['documented_functions']}/"
        f"{metrics['documentation']['total_functions']} "
        f"({metrics['documentation']['coverage_percent']}%)"
    )
    print(
        "Tests                : "
        f"{metrics['tests']['passed']} passed / "
        f"{metrics['tests']['failed']} failed / "
        f"{metrics['tests']['ignored']} ignored"
    )
    coverage = metrics["coverage"]["percent"]
    if coverage is None:
        print("Coverage             : n/a")
    else:
        print(f"Coverage             : {coverage}% via {metrics['coverage']['tool']}")
    print("")


def to_relative_path(path: Path) -> str:
    """Convert a path to a project-relative POSIX-style string."""
    return path.relative_to(ROOT_DIR).as_posix()


def update_brace_depth(current_depth: int, line: str) -> int:
    """Adjust brace depth using the current line content."""
    depth = current_depth + line.count("{") - line.count("}")
    return max(depth, 0)


if __name__ == "__main__":
    raise SystemExit(main())
