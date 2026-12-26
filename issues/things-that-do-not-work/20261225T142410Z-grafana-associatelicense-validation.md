Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.grafana#AWSGrafanaControlPlane
Issue-Commit: 94907178d8846cbda3430f2aea219eb31d4d14c0

# AssociateLicense starts a Grafana Enterprise free trial the model's own licenseType note says workspaces no longer support

_Filed: 2026-12-25T14:24:10Z_
_Operation: AssociateLicense | Class: validation_

> _Note: this issue was identified against the code base at commit `94907178d8846cbda3430f2aea219eb31d4d14c0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`AssociateLicense` accepts `licenseType=ENTERPRISE_FREE_TRIAL` and starts a live 30-day Grafana Enterprise free trial on the workspace: it stores the licence, stamps `free_trial_expiration = now + FREE_TRIAL_PERIOD`, answers 202 and puts the workspace into `UPGRADING`. The only free-trial refusal the handler raises is for a workspace whose trial was ALREADY used up (`free_trial_consumed`), so the FIRST free-trial association of every workspace succeeds.

The model states the opposite in three places, including on the very member the crate cites to justify the feature: `AssociateLicenseRequest$licenseType`, `WorkspaceDescription$licenseType` and `WorkspaceDescription$freeTrialExpiration` each carry the note "Amazon Managed Grafana workspaces no longer support Grafana Enterprise free trials." A `licenseType` the service no longer supports is a parameter value the operation cannot honour, which is what the modelled `ValidationException` (HTTP 400) that this operation declares reports — the same channel the handler already uses for the other two free-trial/licence refusals it raises.

The crate's own justification for implementing the trial rests on a member whose doc carries the note: `FREE_TRIAL_PERIOD` says the span exists so that `WorkspaceDescription$freeTrialExpiration` is "an instant a caller can read rather than a member nothing ever fills" — but the model marks exactly that member as no longer supported, so a member nothing ever fills is what the model describes. The result is that `DescribeWorkspace` and `ListWorkspaces` report `licenseType: ENTERPRISE_FREE_TRIAL` with a `freeTrialExpiration` 30 days out for a workspace the model says can hold no such trial.

## Evidence

Model, `smithy_query(query="doc", shape="AssociateLicenseRequest", member="licenseType")`:
```
<p>The type of license to associate with the workspace.</p> <note> <p> Amazon Managed Grafana workspaces no longer support Grafana Enterprise free trials.</p> </note>
```
The same sentence on the members every read of a workspace reports — `smithy_query(query="doc", shape="WorkspaceDescription", member="freeTrialExpiration")`:
```
<p>If this workspace is currently in the free trial period for Grafana Enterprise, this value specifies when that free trial ends.</p> <note> <p> Amazon Managed Grafana workspaces no longer support Grafana Enterprise free trials.</p> </note>
```
and `smithy_query(query="doc", shape="WorkspaceDescription", member="licenseType")` / `WorkspaceSummary$licenseType`:
```
<p>Specifies whether this workspace has a full Grafana Enterprise license.</p> <note> <p> Amazon Managed Grafana workspaces no longer support Grafana Enterprise free trials.</p> </note>
```

What the handler does instead — services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/ops/associate_license.rs:230-248 refuses a free trial ONLY when one was already used up:
```
        if input.license_type == crate::state::LICENSE_ENTERPRISE_FREE_TRIAL
            && workspace.free_trial_consumed
        {
            return Err(AssociateLicenseErrorModeled::ValidationException(
                ValidationException {
                    message: format!(
                        "workspace {} has already fully used its Grafana Enterprise free trial",
```
and otherwise stores the trial and accepts the change — associate_license.rs:255-265:
```
        if workspace.associate_license(&input.license_type, input.grafana_token, now) {
            workspace.modified = now;
...
            workspace.accept_change(crate::state::WORKSPACE_UPGRADING, now);
```
The span it writes — src/state.rs:668-678:
```
        self.free_trial_expiration = if license_type != LICENSE_ENTERPRISE_FREE_TRIAL {
            None
...
            Some(now + FREE_TRIAL_PERIOD)
        };
```
and the crate's justification, which names the member whose own doc carries the note — src/state.rs:124-134:
```
/// How long a workspace that has just been given a free-trial licence stays in
/// that trial.
///
/// Neither the model nor any request member carries a trial length, so the span is
/// this emulator's OWN choice — 30 days — and it is what makes
/// `WorkspaceDescription$freeTrialExpiration` ("when that free trial ends") an
/// instant a caller can read rather than a member nothing ever fills.
pub const FREE_TRIAL_PERIOD: Duration = Duration::from_secs(30 * 24 * 60 * 60);
```
The handler reads the SAME operation's documentation for the other half of the rule it does enforce (associate_license.rs:186-192, the `ENTERPRISE`-requires-`grafanaToken` refusal), so the note on the same member is the one sentence it skipped.

Test coverage: tests/all/state_roundtrip/workspace_license.rs and tests/all/state_roundtrip/free_trial_consumption.rs pin the trial lifecycle (span, consumption, repeat association) end to end; no row anywhere asserts that a first `ENTERPRISE_FREE_TRIAL` association is refused, so the refusal the quoted note calls for is unpinned.

## Steps to Reproduce

1. Start the emulator with this service mounted.
2. POST /workspaces with {"accountAccessType":"CURRENT_ACCOUNT","permissionType":"CUSTOMER_MANAGED","workspaceRoleArn":"arn:aws:iam::000000000000:role/grafana","authenticationProviders":["AWS_SSO"]} and poll GET /workspaces/{id} until status is ACTIVE.
3. POST /workspaces/{id}/licenses/ENTERPRISE_FREE_TRIAL with no Grafana-Token header.
4. Observe HTTP 202 and a workspace whose licenseType is ENTERPRISE_FREE_TRIAL with freeTrialExpiration set 30 days out — a free trial the model's own licenseType / freeTrialExpiration notes say Amazon Managed Grafana workspaces no longer support.
5. GET /workspaces/{id} and GET /workspaces: both projections report the unsupported free-trial licence and its expiration.
