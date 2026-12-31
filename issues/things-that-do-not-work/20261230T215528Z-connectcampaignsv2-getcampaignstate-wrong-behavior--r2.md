Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: c599eb429d1b9a6928edfc74242e89c0046366cc

# GetCampaignState's header names three of the four lifecycle writers of the state it reports, omitting ResumeCampaign

_Filed: 2026-12-30T21:55:28Z_
_Operation: GetCampaignState | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `c599eb429d1b9a6928edfc74242e89c0046366cc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetCampaignState`'s handler header states WHICH record the operation projects by enumerating the calls that write it, and that enumeration names only three of this service's four lifecycle operations: `StartCampaign`, `PauseCampaign` and `StopCampaign`. `ResumeCampaign` writes exactly the same `lifecycle_state` field through exactly the same shared rule (`act_on_campaign`, `CampaignState::after`), and its own handler header says so in as many words, so the crate states two different sets of writers for one field.

The crate's single home for that rule states the set twice, and both times as all four (`state.rs:13-14` and `state.rs:1921-1922`). The reader of `get_campaign_state.rs` is therefore told that a `Resume` is not among the calls whose transition this operation reports — the one operation a caller polls to observe a resume — while `tests/all/campaign_resume.rs` drives precisely that pairing. Nothing in the handler body is conditioned on the list, so no response changes; what is wrong is the crate contradicting itself about which operations write the state `GetCampaignState` projects, which is the statement a later editor of the lifecycle plane would read to decide which handlers that plane consists of.

## Evidence

The three-item list, in the handler whose whole job is to report that field:

  services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/ops/get_campaign_state.rs:4-6
  //! Reports the campaign's lifecycle state at the instant of the call: the record
  //! `Start`/`Pause`/`StopCampaign` write, as the stored schedule and the clock leave
  //! it (`StoredCampaign::state_at`) — never a constant, and never a write.

The same set, stated as all FOUR by the crate's one home for the rule:

  src/state.rs:13-14
  //! `GetCampaignState` project it, `Start`/`Pause`/`Resume`/`StopCampaign` move its
  //! [`CampaignState`], and `DeleteCampaign` removes it.

  src/state.rs:1921-1922
  /// The state the lifecycle CALLS left this campaign in
  /// (`Start`/`Pause`/`Resume`/`StopCampaign`, through [`CampaignState::after`]).

And the omitted writer, which claims the pairing itself:

  src/ops/resume_campaign.rs:4-6
  //! Puts a suspended campaign back to work: the stored campaign moves from `Paused`
  //! into `Running`. The transition is written to the campaign record
  //! `GetCampaignState` reads, [...]

  src/ops/resume_campaign.rs:189,198
          const ACTION: crate::state::CampaignAction = crate::state::CampaignAction::Resume;
          let moved = state.lock().act_on_campaign(

with the transition the write makes:

  src/state.rs:1510
              (Self::Paused, CampaignAction::Resume) => Some(Self::Running),

Test coverage of the very pairing the list omits:

  tests/all/campaign_resume.rs:60
  /// both cases `GetCampaignState` afterwards reports the expected state.

  tests/all/campaign_lifecycle.rs:550-555 (the `Paused` row of STATE_GATES drives `resume` and
  reads the state back through `campaign_state`).

## Steps to Reproduce

1. Open services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/ops/get_campaign_state.rs and read lines 4-6: the record this operation reports is described as the one `Start`/`Pause`/`StopCampaign` write.
2. Open src/ops/resume_campaign.rs lines 4-6 and 189-200: ResumeCampaign writes the same record through act_on_campaign with CampaignAction::Resume, and says it is 'the campaign record `GetCampaignState` reads'.
3. Open src/state.rs lines 13-14 and 1921-1922: the crate's one home for the rule enumerates the writers as `Start`/`Pause`/`Resume`/`StopCampaign` — four, not three.
4. Confirm the behaviour the list omits is exercised: tests/all/campaign_resume.rs drives POST /v2/campaigns/{id}/resume and then reads GET /v2/campaigns/{id}/state.
