"""Local Git hooks and CI checks for the TEAM fork. Run from the repository root."""

import argparse
import os
import subprocess
import sys
import tomllib
from pathlib import Path


def run(*args):
    subprocess.run(args, check=True)


def git(*args):
    return subprocess.check_output(["git", *args]).decode(errors="surrogateescape")


def changed(diff, status):
    names = git("diff", *diff, "--no-renames", "--name-only", "-z", f"--diff-filter={status}")
    return {Path(name) for name in names.split("\0") if name}


def protected(path):
    return (
        path.parts[0] == "vendor"
        or path.as_posix()
        in {
            "Cargo.toml",
            "core/router/src/lib.rs",
            "core/router/src/main.rs",
            "core/router/tests/all/main.rs",
        }
        or path.match("services/service-*/src/lib.rs")
        or path.match("services/service-*/tests/all/main.rs")
    )


def lint(diff):
    run("git", "diff", *diff, "--check")
    files = changed(diff, "AMT")
    for path in sorted(files | changed(diff, "D")):
        if protected(path):
            sys.exit(f"Generated or protected file changed: {path}")

    # Formatting entire modified AWS modules would introduce unrelated changes.
    header = Path(".emulator/license-header").read_bytes() + b"\n"
    for path in sorted(changed(diff, "A")):
        if path.suffix == ".rs":
            if not path.read_bytes().startswith(header):
                sys.exit(f"Missing license header or blank line: {path}")
            run("rustfmt", "--edition", "2021", "--config", "skip_children=true", "--check", path)

    python = sorted(p for p in files if p.suffix == ".py")
    if python:
        ruff = ["uvx", "ruff@0.17.8"]
        run(*ruff, "check", "--isolated", "--select", "E4,E7,E9,F,I,B", "--", *python)
        run(*ruff, "format", "--isolated", "--line-length", "100", "--check", "--", *python)
    shell = sorted(p for p in files if p.suffix in {".sh", ".bash"})
    if shell:
        run("uvx", "--from", "shellcheck-py==0.12.0.1", "shellcheck", "--", *shell)


def test(diff, ci):
    manifests = {
        Path(*p.parts[:2]) / "Cargo.toml"
        for p in changed(diff, "AMTD")
        if p.parts[0] == "services" and len(p.parts) > 2
    }
    for manifest in sorted(manifests):
        if manifest.exists():
            package = tomllib.loads(manifest.read_text())["package"]["name"]
            run("cargo", "clippy", "--locked", "--no-deps", "-p", package, "--lib", "--examples")
            run("cargo", "test", "--locked", "-p", package, "--tests" if ci else "--lib")
    # Hooks must exercise the code being pushed even if a custom binary is configured.
    env = {k: v for k, v in os.environ.items() if k not in {"EMULATOR_BIN", "TEAM_DIR"}}
    subprocess.run(["./tools/team-local/run.sh", "--native"], env=env, check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=["staged", "lint", "push", "ci"])
    mode = parser.parse_args().mode
    if mode == "staged":
        # When resolving a sync conflict, compare the index with the incoming AWS tree.
        merge = Path(git("rev-parse", "--git-path", "MERGE_HEAD").strip())
        lint(["--cached", "MERGE_HEAD"] if merge.exists() else ["--cached"])
        return

    if mode == "push" and os.environ.get("PRE_COMMIT_TO_REF", "HEAD") != "HEAD":
        if git("rev-parse", "HEAD") != git("rev-parse", os.environ["PRE_COMMIT_TO_REF"]):
            sys.exit("Check out the branch being pushed to run its TEAM checks.")
    diff = ["origin/main...HEAD"]
    lint(diff)
    if mode in {"push", "ci"}:
        test(diff, ci=mode == "ci")


if __name__ == "__main__":
    try:
        main()
    except subprocess.CalledProcessError as error:
        sys.exit(error.returncode)
