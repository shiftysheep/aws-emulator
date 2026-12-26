Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.grafana#AWSGrafanaControlPlane
Issue-Commit: c98afc5488b9275a7d1390a0c3bd418d702da979

# UpdateWorkspaceConfiguration stores a grafanaVersion that is not in the catalogue its own ListVersions publishes as the workspace's upgrade targets

_Filed: 2026-12-25T22:38:51Z_
_Operation: UpdateWorkspaceConfiguration | Class: validation_

> _Note: this issue was identified against the code base at commit `c98afc5488b9275a7d1390a0c3bd418d702da979`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdateWorkspaceConfiguration` is the one operation that MOVES a workspace's Grafana version, and the model ties the set of versions it may move to directly to `ListVersions`. The handler only checks the DIRECTION of the move (`crate::state::is_downgrade`) and never checks that the requested version is a member of the set, so any string that orders at or above the stored version is accepted, persisted, and then reported by `DescribeWorkspaceConfiguration` / `DescribeWorkspace` / `ListWorkspaces` as the version the workspace runs — including a version this emulator's own catalogue says it does not support and which `ListVersions` never offered for that workspace.

The crate already computes that set, in the one place it states the supported versions: `crate::state::upgrade_targets`, which `ListVersions` calls to answer "the versions to which it can be upgraded". The upgrade writer skips the helper the reader uses. The crate also treats "outside the catalogue" as a value the service never issued everywhere else it reads a version from a caller: `catalog_version_order` refuses a `ListVersions` `nextToken` that is not a catalogue entry. So after `UpdateWorkspaceConfiguration` accepts `grafanaVersion: "11.7"` on a workspace that `ListVersions` reported `["12.4","13.2"]` for, the stored workspace reports a version the service's own reader never published and never accepts back as a position in its catalogue.

The crate carves out exactly ONE writer from the catalogue and says so: `CreateWorkspace` ("a workspace may still be pinned to one — `CreateWorkspace` stores the version it is given"). No comment in the crate extends that carve-out to the upgrade path, whose own member documentation points the caller at `ListVersions` for the admissible set.

## Evidence

The model states the admissible set for this member — `smithy_query(query="doc", shape="UpdateWorkspaceConfigurationRequest", member="grafanaVersion")`:
```
"<p>Specifies the version of Grafana to support in the workspace. If not specified, keeps the current version of the workspace.</p> <p>Can only be used to upgrade (for example, from 8.4 to 9.4), not downgrade (for example, from 9.4 to 8.4).</p> <p>To know what versions are available to upgrade to for a specific workspace, see the <a ...>ListVersions</a> operation.</p>"
```
and `smithy_query(query="doc", shape="ListVersions")` says what that operation reports:
```
"<p>Lists available versions of Grafana. These are available when calling <code>CreateWorkspace</code>. Optionally, include a workspace to list the versions to which it can be upgraded.</p>"
```

The handler checks only the direction — services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/ops/update_workspace_configuration.rs:199-220:
```
        // The version member upgrades only, so a request naming an earlier version
        // than the workspace runs is refused before anything is written. The ordering
        // is `crate::state`'s, the one `ListVersions`' upgrade catalogue reads.
        if let Some(requested) = input.grafana_version.as_deref() {
            if crate::state::is_downgrade(&workspace.grafana_version, requested) {
```
…and then stores whatever was asked for — update_workspace_configuration.rs:240-242:
```
        if let Some(requested) = input.grafana_version {
            workspace.grafana_version = requested;
        }
```

The set it never consults, which the sibling reader does — src/state.rs:1486-1499:
```
/// The versions a workspace running `current` can be upgraded to: the supported
/// versions strictly newer than it, oldest first.
///
/// `UpdateWorkspaceConfigurationRequest$grafanaVersion` is what consumes this
/// set — it "[c]an only be used to upgrade ..., not downgrade" — so the current
/// version and every older one is not an upgrade target.
pub fn upgrade_targets(current: &str) -> Vec<String> {
```
and src/ops/list_versions.rs:202 is the only caller:
```
                crate::state::upgrade_targets(&workspace.grafana_version)
```

The crate's own statement that this set is THE supported set, and the carve-out it grants to exactly one writer — src/state.rs:55-74:
```
/// The Grafana versions this emulator supports, OLDEST FIRST.
///
/// This is the emulator's single statement of the supported set: the catalogue
/// `ListVersions` publishes ("Lists available versions of Grafana. These are
/// available when calling CreateWorkspace"), the one [`DEFAULT_GRAFANA_VERSION`]
/// reads "latest" off, and the one [`upgrade_targets`] computes an upgrade set
/// from.
...
/// A major it has retired ... is not in the set, and a workspace may still be pinned to
/// one — `CreateWorkspace` stores the version it is given.
pub const SUPPORTED_GRAFANA_VERSIONS: &[&str] = &["9.4", "10.4", "12.4", "13.2"];
```

The crate refuses an out-of-catalogue version everywhere it reads one back from a caller — src/state.rs:1501-1516:
```
/// Every set `ListVersions` serves is a subset of [`SUPPORTED_GRAFANA_VERSIONS`]
/// ... so the only
/// tokens it ever issues are catalogue versions, and a value outside the
/// catalogue is a token it never handed out.
pub fn catalog_version_order(token: &str) -> Option<Vec<u64>> {
    SUPPORTED_GRAFANA_VERSIONS
        .contains(&token)
```

Test coverage: tests/all/workspace_configuration.rs:339-390 (`the_version_member_upgrades_only`) is the suite for this member; its stated rule is the ordering relation alone ("`grafanaVersion` \"Can only be used to upgrade ..., not downgrade\" ... The rows differ along the ordering relation between the two versions, the number of components and whether the string is a numbered version at all"), and two of its rows currently pin acceptance of versions the catalogue does not hold — `("components are ordered numerically, so 9.10 is later than 9.4", "9.4", Some("9.10"), true, "9.10")` and `("a longer version with the same prefix is later", "10.4", Some("10.4.1"), true, "10.4.1")` — so a fix has to restate those two ordering rows over catalogue entries (for example 9.4 → 10.4 → 12.4 → 13.2, which `tests/all/list_versions.rs` already treats as the published set). The downgrade rows and the "no version keeps the current one" / "the same version is not a downgrade" rows are unaffected.

## Steps to Reproduce

1. Start the emulator with this service mounted.
2. POST /workspaces with {"accountAccessType":"CURRENT_ACCOUNT","permissionType":"CUSTOMER_MANAGED","authenticationProviders":["AWS_SSO"],"workspaceRoleArn":"arn:aws:iam::000000000000:role/R","grafanaVersion":"10.4"} and wait for the workspace to report ACTIVE.
3. GET /versions?workspace-id=<id> — observe grafanaVersions ["12.4","13.2"], the versions the service says the workspace can be upgraded to.
4. PUT /workspaces/<id>/configuration with {"configuration":"{}","grafanaVersion":"11.7"} — observe HTTP 202 (accepted), although 11.7 was not in the set step 3 published.
5. GET /workspaces/<id>/configuration — observe grafanaVersion "11.7", a version the emulator's own SUPPORTED_GRAFANA_VERSIONS does not hold and which ListVersions never offered.
6. GET /versions?workspace-id=<id>&nextToken=11.7 — observe HTTP 400 ValidationException ("nextToken \"11.7\" is not a token returned by ListVersions"), i.e. the same version the writer accepted is one the reader says the service never issued.
