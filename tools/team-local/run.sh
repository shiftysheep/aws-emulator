#!/usr/bin/env bash
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
cache="$root/target/team-local"
mkdir -p "$cache"
team_commit=5f144c94b14ce2a0f354462b73bc10144d0abd32
team="${TEAM_DIR:-$root/target/team-source}"
if [[ -z "${TEAM_DIR:-}" ]]; then
    if [[ ! -d "$team/.git" ]]; then
        git clone --no-checkout --filter=blob:none https://github.com/aws-samples/iam-identity-center-team.git "$team"
        git -C "$team" checkout --detach "$team_commit"
    fi
    if [[ $(git -C "$team" rev-parse HEAD) != "$team_commit" ]]; then
        echo "Unexpected TEAM revision. Set TEAM_DIR to test a custom checkout." >&2
        exit 1
    fi
fi

# Default to the checked-out code. Use the pinned AWS release only as a control.
if [[ -n "${EMULATOR_BIN:-}" ]]; then
    binary=$EMULATOR_BIN
elif [[ " $* " != *" --compat "* ]]; then
    (cd "$root" && cargo build --locked --example team_local \
        -p service-com-amazonaws-sfn-awsstepfunctions --target-dir "$root/target")
    binary="$root/target/debug/examples/team_local"
else
    binary="$cache/package/opt/aws-emulator/bin/aws-emulator"
    if [[ ! -x "$binary" ]]; then
        if [[ $(uname -sm) != 'Linux x86_64' ]]; then
            echo "Set EMULATOR_BIN to a compatible local aws-emulator binary." >&2
            exit 1
        fi
        url=https://downloads.aws.com/aws-emulator/packages/aws-emulator/LTS/aws-emulator_1.0.1367-1_amd64.deb
        curl -fsSL --retry 2 "$url" -o "$cache/emulator.deb"
        echo "37cbc43856fa4c506077c105c217aa757f5240db76f87dd823b6944b2a01c2e1  $cache/emulator.deb" | sha256sum -c -
        dpkg-deb -x "$cache/emulator.deb" "$cache/package"
    fi
fi

exec uv run --script "$root/tools/team-local/scenario.py" "$binary" "$team" "$@"
