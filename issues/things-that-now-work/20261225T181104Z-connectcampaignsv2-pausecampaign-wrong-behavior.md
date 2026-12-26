Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: f8ab0f3544187340c4c274cbc64a19c34c8ba42f

# campaign_lifecycle.rs's module header names InvalidCampaignStateException for an illegal lifecycle transition, which its own helper doc, its own assertion and every lifecycle handler contradict with ConflictException

_Filed: 2026-12-25T18:11:04Z_
_Operation: PauseCampaign | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f8ab0f3544187340c4c274cbc64a19c34c8ba42f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/campaign_lifecycle.rs` is one of this crate's end-to-end suites for the four lifecycle actions, and its module header states the rule the suite exists to pin:

"`GetCampaignState` reports the state the last legal `Start`/`Pause`/`Stop` wrote, and an illegal transition is refused with HTTP 409 `InvalidCampaignStateException` leaving the state alone".

That sentence is false against the crate, and against the SAME FILE. `PauseCampaign`, `StartCampaign`, `ResumeCampaign` and `StopCampaign` all route a state refusal through `crate::state::...::act_on_campaign` and map `LifecycleRejected::IllegalAction` to the modelled `ConflictException`, never to `InvalidCampaignStateException`; `crate::state::campaign_invalid_state_message` — the one sentence those refusals are worded with — documents itself as answered "at HTTP 409 under the modelled `ConflictException`"; and the very function in `campaign_lifecycle.rs` that drives the illegal transitions says so in its own doc ("each illegal one answers 409 `ConflictException`") and asserts exactly that (`error_code(&body).ends_with("ConflictException")`). Because `"InvalidCampaignStateException"` does not end with `"ConflictException"`, the assertion really does distinguish the two, so the header's claim and the file's assertion cannot both be describing the same wire.

There is no wire-visible divergence today — the handlers and the assertions agree with each other — which is why this is LOW. The defect is that the suite written to state the lifecycle contract for a reader announces the WRONG modelled error for the one refusal it drives nine times, inside the same file that asserts the right one. A reader who takes the header at face value, or an author extending the lifecycle plane from it, routes a lifecycle refusal through `configurable_campaign`/`InvalidCampaignStateException` — the exact mis-migration the crate's own gate doc warns against. The fix is doc-only: correct the header bullet to `ConflictException` (and, if the bullet is to stay exhaustive, say that the clock-derived `Completed` state is reported beside what the last legal call wrote). No handler, no response and no existing assertion changes.

NOT A DUPLICATE of the open issue `20261220T092441Z-connectcampaignsv2-startcampaign-wrong-behavior`: that issue cites exactly two drifted sentences — `src/state.rs`'s `CampaignState::accepts_configuration_change` doc and `tests/all/configuration_state_gate_membership.rs:10-15` — and its subject is the gate's MEMBERSHIP rule ("an operation is state-gated exactly where its own model declares that error"). It quotes `campaign_lifecycle_is_one_rule.rs` only as the suite that pins the code side. `tests/all/campaign_lifecycle.rs` is a different file, is cited nowhere in that issue, and its sentence is not a membership claim but a flat statement of which error an illegal lifecycle transition answers.

## Evidence

THE FALSE CLAIM — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/campaign_lifecycle.rs:13-15 (module header):

```
//! * `GetCampaignState` reports the state the last legal `Start`/`Pause`/`Stop`
//!   wrote, and an illegal transition is refused with HTTP 409
//!   `InvalidCampaignStateException` leaving the state alone;
```

THE SAME FILE SAYING THE OPPOSITE — campaign_lifecycle.rs:414-417 (doc of `get_campaign_state_reports_what_the_lifecycle_calls_wrote`, the test that drives those refusals):

```
/// A campaign starts `Initialized`, and each legal action is reported by
/// `GetCampaignState`; each illegal one answers 409 `ConflictException` naming the
/// campaign and the state it is at, and leaves the state exactly where it was. The
/// sequence covers every legal transition and every refusal reachable through the API.
```

and its assertion — campaign_lifecycle.rs:489-494, which really does tell the two errors apart (`"InvalidCampaignStateException"` does not end with `"ConflictException"`):

```
        if *expected_status == 409 {
            assert!(
                error_code(&body).ends_with("ConflictException"),
                "case {case:?}: expected ConflictException, got {}",
                error_code(&body)
            );
```

over rows that include the PAUSE refusals the header is about — campaign_lifecycle.rs:461-472:

```
        ("pause", 409, "Initialized"),
...
        ("start", 409, "Running"),
...
        ("pause", 409, "Paused"),
...
        ("stop", 409, "Stopped"),
        ("pause", 409, "Stopped"),
```

THE HANDLER — src/ops/pause_campaign.rs:214-226 (and identically start_campaign.rs:221-226, resume_campaign.rs:226-231, stop_campaign.rs):

```
                // The action is not legal from the state the campaign is at NOW, which
                // the refusal names ... the refusal is
                // the `ConflictException` this operation's model declares, worded by
                // the shared state-gate sentence.
                crate::state::LifecycleRejected::IllegalAction { .. } => {
                    PauseCampaignErrorModeled::ConflictException(ConflictException {
                        message: rejected.message(),
                        x_amz_error_type: None,
                    })
                }
```

THE CRATE'S OWN STATEMENT OF THE RULE — src/state.rs:2605-2609 (doc of `campaign_invalid_state_message`, the sentence those refusals carry):

```
/// What this service answers when a campaign's own `CampaignState` does not permit
/// the action a request asks of it — a lifecycle transition
/// ([`CampaignState::after`]) or a batch of outbound requests
/// ([`CampaignState::takes_outbound_requests`]) — at HTTP 409 under the modelled
/// `ConflictException`.
```

and the refusal path the handler reaches it through — src/state.rs:3509-3519:

```
impl LifecycleRejected {
    /// The sentence this refusal is reported with.
    pub fn message(&self) -> String {
        match self {
...
            Self::IllegalAction { id, state } => campaign_invalid_state_message(id, *state),
```

TEST COVERAGE SURVEYED (why this is doc-only and LOW): the code side is pinned twice over — campaign_lifecycle.rs:489-494 above, and tests/all/campaign_lifecycle_is_one_rule.rs:206-210, which drives all four actions from every state including `Stopped` and the clock's `Completed` and likewise asserts `ConflictException`. Every other suite of this crate that names `InvalidCampaignStateException` in its header scopes it to a CONFIGURATION writer (campaign_source_update.rs:23, campaign_schedule_update.rs:23, campaign_entry_limits.rs:22, campaign_flow_association.rs:21, campaign_communication_limits.rs:22, campaign_configuration_is_one_rule.rs:14), so campaign_lifecycle.rs:15 is the single outlier: `grep -rn 'InvalidCampaignStateException' tests/all` shows it is the only occurrence in the file and the only one attached to a lifecycle ACTION.

## Steps to Reproduce

1. Read services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/campaign_lifecycle.rs:13-15: the module header states that "an illegal transition is refused with HTTP 409 `InvalidCampaignStateException`".
2. Read campaign_lifecycle.rs:414-417 and :489-494 in the same file: the test that drives those refusals documents and asserts `ConflictException`, and the assertion `error_code(&body).ends_with("ConflictException")` would fail for `InvalidCampaignStateException`.
3. Run `grep -n 'ConflictException\|InvalidCampaignState' tests/all/campaign_lifecycle.rs`: line 15 is the only mention of `InvalidCampaignStateException`; lines 415, 491 and 492 name `ConflictException`.
4. Read src/ops/pause_campaign.rs:221-226 (and start_campaign.rs:221-226, resume_campaign.rs:226-231, stop_campaign.rs): every lifecycle handler maps `LifecycleRejected::IllegalAction` to `ConflictException`; none constructs `InvalidCampaignStateException`.
5. Read src/state.rs:2605-2609 and :3509-3519: the crate states that a refusal of a campaign ACTION is answered "at HTTP 409 under the modelled `ConflictException`", so the handlers are the correct side and the header sentence is the drifted one.
6. Run `cargo test -p service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2 campaign_lifecycle`: it passes while asserting `ConflictException`, confirming that correcting the header bullet changes no response and no assertion.
