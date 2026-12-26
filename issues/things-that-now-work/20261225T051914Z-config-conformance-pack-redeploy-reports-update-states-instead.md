Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: config.deploy-conformance-pack-duplicate-create-rejected
Issue-Shape-Id: com.amazonaws.configservice#StarlingDoveService
Issue-Key: config.deploy-conformance-pack-duplicate-create-rejected|_poll_until#21|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService
Issue-Commit: 2a86549c32b0c9ae9efe162f722dd448bd38efc2

# config conformance-pack redeploy reports UPDATE_* states instead of staying CREATE_COMPLETE

> _Note: this issue was identified against the code base at commit `2a86549c32b0c9ae9efe162f722dd448bd38efc2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConformancePackStatus

## Description
One net-new root cause in the AWS Config emulator, grounded in the only failing behavioral check under `### config` that the replay reports with no owner and no scaffold stub (every other config / cloudformation__config / config__lambda / config__sqs failure in this run is marked OWNED by an open issue or ALREADY FILED).

Cause 1 of 1: a second PutConformancePack for a pack that already exists (the idempotent redeploy/update) makes DescribeConformancePackStatus report that pack as UPDATE_IN_PROGRESS and then UPDATE_COMPLETE, where AWS keeps reporting the pack's creation states.

AWS: recorded behavior only for the state a redeploy reports. The behavioral check's own statement of AWS's behavior is "A pack update never reports an UPDATE_* state (ConformancePackState stays CREATE_COMPLETE), so LastUpdateCompletedTime advancing is the signal that the update ran." i.e. after a PutConformancePack that updates an existing custom pack, DescribeConformancePackStatus keeps `ConformancePackStatusDetail.ConformancePackState` at CREATE_COMPLETE (HTTP 200) and signals that the re-requested workflow ran by advancing `LastUpdateCompletedTime` (modelled as "Last time when conformation pack creation and update was successful"). Smithy (services/service-com-amazonaws-configservice-starlingdoveservice/smithy-model/com-amazonaws-configservice-starlingdoveservice.json): ConformancePackState is an enum whose values do include UPDATE_IN_PROGRESS / UPDATE_COMPLETE / UPDATE_FAILED and whose member documentation describes them, but the model only enumerates which values the member MAY carry — it does not say the custom-pack redeploy path reaches them, and the recording shows it does not. Where model wording and recording disagree, the recording is the requirement. ConformancePackStatusDetail.ConformancePackState is required, LastUpdateRequestedTime is required and LastUpdateCompletedTime is optional.

Emulator: the PutConformancePack handler marks the entry `deployment_updates_the_pack` when the pack name is already in the store, and ConformancePackEntry::state_at then selects the (UPDATE_IN_PROGRESS, UPDATE_FAILED, UPDATE_COMPLETE) triple instead of the (CREATE_IN_PROGRESS, CREATE_FAILED, CREATE_COMPLETE) one. So after the second Put the pack reads back with ConformancePackState='UPDATE_IN_PROGRESS' for the settle span and 'UPDATE_COMPLETE' from then on, permanently — the pack never returns to CREATE_COMPLETE. Everything else in the check lines up: the creation reaches CREATE_COMPLETE, the in-flight duplicate Put is correctly refused with ResourceInUseException and the documented message, and the rejected template leaves no rule behind.

Why: a client's standard wait-for-pack-ready loop polls DescribeConformancePackStatus for CREATE_COMPLETE (or CREATE_FAILED) and treats everything else as not-yet-settled. Against AWS that loop terminates after an update; against the emulator it NEVER terminates, because the pack parks in UPDATE_COMPLETE, a value the client's terminal set does not contain. The failing check hangs for exactly this reason (its post-update poll predicate requires `ConformancePackState in (CREATE_COMPLETE, CREATE_FAILED)` together with an advanced LastUpdateCompletedTime) and is killed by the 60 s check budget, so the divergence manifests as an unbounded wait rather than a wrong field read once. Any tooling that gates on pack readiness after re-putting a template deadlocks.

Fix: the conformance-pack state projection and the flag that feeds it — the per-entry deployment-kind flag written by the PutConformancePack handler and the state selection in ConformancePackEntry::state_at that DescribeConformancePackStatus reads through. A redeploy of an existing CUSTOM pack must keep reporting the creation states and record its completion by advancing LastUpdateCompletedTime; it must not relabel the pack's state as UPDATE_*.

Traces: behavioral check config.deploy-conformance-pack-duplicate-create-rejected (the post-update poll; the rejection half of that check passes).

## Evidence
Behavioral suite run against the emulator built from this checkout: 211/237 passed, 21 mismatched, 5 errored. Under `### config`:

  [mismatch] config.deploy-conformance-pack-duplicate-create-rejected — "Check timed out after 60.0s" (no OWNED by / ALREADY FILED marker; the other 13 config failures are all marked owned or already filed).

Where in the check it hangs: after the pack reaches CREATE_COMPLETE and the duplicate-create refusal is verified, the check re-puts template B and polls

    config.describe_conformance_pack_status(ConformancePackNames=[pack])["ConformancePackStatusDetails"][0]

until `LastUpdateCompletedTime != prior` AND `ConformancePackState in ("CREATE_COMPLETE", "CREATE_FAILED")`, with timeout_s=180. Expected (recorded AWS): ConformancePackState='CREATE_COMPLETE' with an advanced LastUpdateCompletedTime. Actual (emulator): ConformancePackState='UPDATE_IN_PROGRESS' for the settle span and 'UPDATE_COMPLETE' thereafter, so the predicate can never be satisfied and the check is killed at the 60 s budget before its own 180 s poll deadline.

Source of the behavior in this checkout:
  - services/service-com-amazonaws-configservice-starlingdoveservice/src/state/conformance_pack.rs lines 189-210: `state_at` picks (UPDATE_IN_PROGRESS, UPDATE_FAILED, UPDATE_COMPLETE) whenever `deployment_updates_the_pack` is set, else the CREATE_* triple.
  - services/service-com-amazonaws-configservice-starlingdoveservice/src/state/conformance_pack.rs lines 138-148: `deployment_updates_the_pack` is documented as "whether the deployment this entry reports UPDATES a pack this account already held", taken from whether the pack was in the store when the deployment was requested — i.e. it is set by every second-and-later PutConformancePack for the same name.
  - services/service-com-amazonaws-configservice-starlingdoveservice/src/ops/describe_conformance_pack_status.rs line 267: the page is built from `entry.to_status_detail(now)`, which reads `state_at`.
  - services/service-com-amazonaws-configservice-starlingdoveservice/src/state.rs line 819: CONFORMANCE_PACK_DEPLOY_SETTLE_AFTER = 500 ms, so the UPDATE_COMPLETE value is what every poll after the first half-second observes — the pack stays in it indefinitely.

Not in scope of this issue (they pass): the ResourceInUseException refusal of the in-flight duplicate Put, its message "A workflow is currently in progress for the Conformance Pack: <ConformancePackName>. Please try later." (fixed text with the request's pack name as the one variable part, emitted by state::conformance_pack_workflow_in_progress_message), and the rule-set effect of the rejected template.

## Steps to Reproduce
1. git clone the repository and boot the emulator built from that checkout.
2. Replay the behavioral suite (run_behavioral_suite) and observe check config.deploy-conformance-pack-duplicate-create-rejected time out at 60 s.
3. By hand: ensure an active configuration recorder and delivery channel, then call PutConformancePack with a new ConformancePackName and a YAML TemplateBody declaring one AWS::Config::ConfigRule.
4. Poll DescribeConformancePackStatus(ConformancePackNames=[name]) until ConformancePackStatusDetails[0].ConformancePackState == 'CREATE_COMPLETE'; note LastUpdateCompletedTime.
5. Call PutConformancePack again for the SAME name with a different TemplateBody (the idempotent redeploy), then poll DescribeConformancePackStatus again.
6. Expected: ConformancePackState stays 'CREATE_COMPLETE' and LastUpdateCompletedTime advances past the value noted in step 4. Actual: ConformancePackState becomes 'UPDATE_IN_PROGRESS' and then settles at 'UPDATE_COMPLETE' and stays there, so a client waiting for CREATE_COMPLETE/CREATE_FAILED waits forever.
