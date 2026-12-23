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

## Updating from AWS

Keep `main` tracking `origin/main` (AWS). Keep the runner and the Step Functions
binding in separate commits on `team/identity-center`. With a clean working
tree and a local topic branch, refresh and verify with

```sh
git fetch origin
git switch main
git merge --ff-only origin/main
git switch team/identity-center
git rebase main
cargo test --locked -p service-com-amazonaws-sfn-awsstepfunctions --lib
./tools/team-local/run.sh
```

If others build on a shared topic branch, use `git merge main` there to
preserve published history. If the rebase conflicts, `git rebase --abort`
restores the original topic branch. No changes to the generated router,
Smithy models, root manifest, vendored framework or TEAM checkout are needed.

When AWS adds native support, run this test against an unmodified upstream
binary with `EMULATOR_BIN`. If the checks pass, drop the Step Functions binding
commit on the next rebase and keep the runner for regression testing.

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
