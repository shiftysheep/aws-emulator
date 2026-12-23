# Local AWS TEAM backend check

Run from the emulator repository root with Bash, Git, uv and the
[emulator build prerequisites](../../README.md#prerequisites).

```sh
./tools/team-local/run.sh
```

The default builds the [team_local example](../../services/service-com-amazonaws-sfn-awsstepfunctions/examples/team_local.rs)
from this checkout. It mounts Step Functions, IAM, STS, Identity Store, SSO
Admin and DynamoDB on one engine. The first build can take several minutes
and tens of GB because of transitive dependencies. Incremental builds reuse
the workspace target directory.

The runner downloads [AWS TEAM](https://github.com/aws-samples/iam-identity-center-team/tree/5f144c94b14ce2a0f354462b73bc10144d0abd32)
and Python dependencies. Keep your own TEAM changes outside the disposable
`target/` directory and set `TEAM_DIR` to your trusted checkout to test them.
Each test starts a new emulator on a loopback port with TLS and SigV4 enabled.
The test process clears inherited AWS settings, uses a temporary home for
credentials and the CA, and stops the emulator on exit. Add `--verbose` for the
sample's handler logs. No AWS account or deployment is needed.

## What runs

* TEAM's `teamgetUsers`, `teamgetIdCGroups` and `teamListGroups` Python handlers
  discover a test user and group in Identity Store.
* `teamvalidateRequest` reads group eligibility from DynamoDB. The test checks
  both positive and negative cases.
* `teamRouter` receives synthetic DynamoDB stream images after the fields
  normally populated by AppSync are present. The test captures the AppSync
  error updates for self-approval and excessive duration.
* The approval workflow echoes the pending request without granting access.
  Simulated approval and revocation start shortened workflows with the
  actual SDK task resources and parameters from
  [TEAM's template](https://github.com/aws-samples/iam-identity-center-team/blob/5f144c94b14ce2a0f354462b73bc10144d0abd32/amplify/backend/custom/stepfunctions/stepfunctions-cloudformation-template.json).
  The test polls both operations and verifies the resulting assignments.
  It also checks the error for a second revoke and the effect of separate
  IAM denies on the instance, permission set and target account.

The scenario excludes the UI, SAML, Cognito, AppSync, live stream delivery,
Lambda hosting, notifications, scheduled expiry, audit logs and multi-account
OU policies. It checks assignments and the workflow's execution role. It does
not establish what a portal-issued session may do or when it stops working.

## Fork checks

Use Python 3.11+ for the hooks. Install them once per clone from the repository
root on `team/identity-center`. The hooks skip branches without the configuration,
including the unmodified AWS `main` branch.

```sh
rustup component add rustfmt clippy
uv tool install pre-commit
pre-commit install --allow-missing-config -t pre-commit -t pre-push
```

Before a commit, the hooks check staged changes for whitespace errors, conflict
markers and edits to protected files. They check new Rust files with rustfmt and
the repository license header, Python with Ruff and shell scripts with ShellCheck.
uv downloads the pinned linters on first use.

Before a push, the hooks compare the checked-out branch with its common ancestor
with `origin/main`. They repeat the lint checks, run Clippy and unit tests for
changed services, then run native TEAM against the pinned sample. Clippy
warnings from AWS code are advisory. GitHub Actions also runs service integration
tests and reports RustSec advisories for the shared lockfile. To run the checks
by hand, use one of the following commands.

```sh
python3 tools/team-local/checks.py lint
python3 tools/team-local/checks.py push
python3 tools/team-local/checks.py ci
```

## Updating from AWS

In [this fork](https://github.com/shiftysheep/aws-emulator), `origin` is the
fork and `upstream` is [AWS](https://github.com/aws/aws-emulator). Keep
fork changes on the default branch, `team/identity-center`.

[Sync AWS upstream](https://github.com/shiftysheep/aws-emulator/actions/workflows/team-sync.yml)
runs daily at 06:17 UTC or manually from the Actions tab. It fast-forwards the
fork's `main` to AWS and asks GitHub to merge that exact commit into the TEAM
branch. It never force-pushes. A diverged mirror or a conflict fails the run and
leaves the TEAM branch unchanged. After a new merge, the workflow runs the
checks on the merged commit. A failing check does not roll back the merge.

To refresh a clean local checkout after a successful sync, run

```sh
git fetch origin
git switch team/identity-center
git merge --ff-only origin/team/identity-center
```

If GitHub reports a merge conflict, first refresh the checkout as above, then
run `git merge origin/main`. Resolve the conflicts, stage the resolutions,
commit and push the TEAM branch. Use `git merge --abort` to cancel. Leave
`main` for AWS updates.

When AWS adds native support, test an unmodified upstream binary with
`EMULATOR_BIN`. If the checks pass, retire the Step Functions binding and
keep the runner for regression testing.

## Other builds

```sh
TEAM_DIR=/path/to/iam-identity-center-team ./tools/team-local/run.sh
EMULATOR_BIN=/path/to/aws-emulator ./tools/team-local/run.sh --native
./tools/team-local/run.sh --compat
```

`--native` is the default. `--compat` uses the [AWS Linux x86-64 package](https://docs.aws.amazon.com/emulator/latest/userguide/versioning.html)
for v1.0.1367 (`dc9cc800f0`) unless `EMULATOR_BIN` overrides it. The download
uses curl, sha256sum and dpkg-deb. This release reports `States.Runtime` for
the native grant task. Compatibility mode explicitly substitutes Pass states
and calls SSO Admin from Python. It skips execution-role and SDK error checks
and never runs automatically on failure.
