Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.account#Account
Issue-Commit: e51219381ca39dd3fe247a91d9f599e3b28f7204

# PutMpaConfiguration associates an approval team whose ARN names another account, although the member's own documentation requires a team in the calling account

_Filed: 2026-12-29T11:09:53Z_
_Operation: PutMpaConfiguration | Class: validation_

> _Note: this issue was identified against the code base at commit `e51219381ca39dd3fe247a91d9f599e3b28f7204`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`MpaApprovalTeamArn`'s own documentation states three requirements beyond its `@pattern`: the team "must be an `AWS::MPA::ApprovalTeam` in the calling account, must be active, and must not be pending deletion", plus "It must be different from the team that is currently associated with the account."

The handler enforces only the LAST of those clauses. The account segment of the submitted ARN — which is exactly what says whose team it is — is parsed and then deliberately thrown away: `approval_team_arn_parts` destructures the six ARN fields and binds the account field to `_account`, checking only `arn`/`mpa`/non-empty region/non-empty team name. So a request naming `arn:aws:mpa:eu-west-2:123456789012:approval-team/Team.One_2` is admitted on an emulator whose calling account is `000000000000`, recorded as that account's pending configuration request, and — once the clock-owed approval settles — reported back by `GetMpaConfiguration` as the team protecting the organization.

The result is also internally incoherent, which is a second symptom of the same gap: the approval session the put mints for that team is built with `::engine::emulator_arn`, whose account field is ALWAYS the emulator's own account. A team of account `123456789012` therefore gets a session ARN of account `000000000000` — a session of the calling account for a team the store says belongs to someone else. Nothing in the crate reconciles the two account fields.

The crate is not missing the machinery to refuse this: it already decides two other non-pattern rules about this very member (`state::not_an_approval_team_arn`, `state::team_already_associated`), both wording a 400 `ValidationException` whose `fieldList` names `MpaApprovalTeamArn`, and the calling account is available through the same `::engine::emulator_account_id()` that `state::default_account_id` already reads. Only the "in the calling account" clause is left undecided. (The "active"/"not pending deletion" clauses need an approval-team registry this service does not bind and are NOT part of this finding.)

NOTE on dedup: this is a different gap from the already-FIXED `account/PutMpaConfiguration/validation` issue (a `ClientToken` retried with a different `RequesterComment`), which concerns idempotency and not the team ARN's account field.

## Evidence

MODEL — `smithy_query(query="doc", shape="PutMpaConfigurationRequest", member="MpaApprovalTeamArn")`:
  "The Amazon Resource Name (ARN) of the multi-party approval team to associate with the account. The team must be an `AWS::MPA::ApprovalTeam` in the calling account, must be active, and must not be pending deletion. It must be different from the team that is currently associated with the account."

HANDLER — the only team refusals it decides, `services/service-com-amazonaws-account-account/src/ops/put_mpa_configuration.rs:196-204`:
```
        let Some(requested_team) = crate::state::MpaTeam::from_arn(
            &input.mpa_approval_team_arn,
            &input.protected_actions_version,
        ) else {
            return Err(PutMpaConfigurationErrorModeled::ValidationException(
                crate::state::not_an_approval_team_arn(),
            )
            .into());
        };
```
and `put_mpa_configuration.rs:267-281`, which quotes and enforces the LAST clause of that same documentation sentence while the "in the calling account" clause is never checked:
```
        // The team asked for "must be different from the team that is currently
        // associated with the account": ...
        if account
            .mpa
            .team
            .as_ref()
            .is_some_and(|team| team.team_arn == requested_team.team_arn)
```

THE ACCOUNT FIELD IS PARSED AND DISCARDED — `services/service-com-amazonaws-account-account/src/state/mpa.rs:168-178`:
```
fn approval_team_arn_parts(team_arn: &str) -> Option<(&str, &str)> {
    let segments: Vec<&str> = team_arn.splitn(6, ':').collect();
    let [prefix, _partition, service, region, _account, resource] = segments[..] else {
        return None;
    };
    if prefix != "arn" || service != MPA_ARN_SERVICE {
        return None;
    }
    let team_name = resource.strip_prefix(APPROVAL_TEAM_RESOURCE)?;
    (!region.is_empty() && !team_name.is_empty()).then_some((region, team_name))
}
```

THE MINTED SESSION CARRIES A DIFFERENT ACCOUNT THAN THE TEAM — `services/service-com-amazonaws-account-account/src/state/mpa.rs:153-163`:
```
    pub fn new_session_arn(&self) -> String {
        ::engine::emulator_arn(
            MPA_ARN_SERVICE,
            &self.region,
```
against `vendor/server/src/lib.rs:161-172`:
```
/// Build a canonical AWS ARN for an emulated resource:
/// `arn:aws:{service}:{region}:000000000000:{resource}`.
///
/// The account segment is always [`EMULATOR_ACCOUNT_ID`], ...
```

TEST COVERAGE — the behaviour is currently pinned, but for a PATTERN-only reason that the member's documentation contradicts: `services/service-com-amazonaws-account-account/tests/all/account_settings.rs:947-957`:
```
/// Approval team ARNs spanning what `MpaApprovalTeamArn`'s `@pattern`
/// ... admits: Regions of different length, different 12-digit accounts and team
/// names using each admitted punctuation class, down to one character.
const APPROVAL_TEAMS: [&str; 4] = [
    "arn:aws:mpa:us-east-1:000000000000:approval-team/root-access",
    "arn:aws:mpa:eu-west-2:123456789012:approval-team/Team.One_2",
    "arn:aws:mpa:ap-southeast-4:999999999999:approval-team/a",
    "arn:aws:mpa:us-gov-west-1:000000000001:approval-team/gov.team-01",
];
```
and `account_settings.rs:1008-1016`, which asserts every one of them answers 202 and reaches `MpaApprovalTeamArn` in effect:
```
    let started = put_mpa_configuration(router, configuration_request(team_arn)).await;
    assert_eq!(
        started.status, 202,
```
`tests/all/account_settings.rs:1035-1038` only asserts the session ARN's account segment `is_account_id(..)`, never that it is the TEAM's account, so the mismatch above is unpinned.

## Steps to Reproduce

1. Boot an emulator carrying only this service; its calling account is the emulator account id `000000000000` (`state::default_account_id`).
2. POST /putMpaConfiguration with body {"MpaApprovalTeamArn": "arn:aws:mpa:eu-west-2:123456789012:approval-team/Team.One_2", "ProtectedActionsVersion": "V1"} — an ARN inside the modelled @pattern whose account field is NOT the calling account.
3. Observe HTTP 202 and a `NewTeamSessionArn` of the form arn:aws:mpa:eu-west-2:000000000000:session/Team.One_2/<id> — an approval session of the CALLING account for a team the request said belongs to 123456789012.
4. Wait for the clock-owed approval (MPA_APPROVAL_DECISION, 500ms) and POST /getMpaConfiguration: `MpaApprovalTeamArn` reports the foreign-account team as the one in effect, and (because `settled_approval_team` gates them) GetPrimaryEmail/StartPrimaryEmailUpdate/AcceptPrimaryEmailUpdate now accept the standalone call on the strength of it.
5. Expected from the member's own documentation ("The team must be an AWS::MPA::ApprovalTeam in the calling account"): a 400 ValidationException naming MpaApprovalTeamArn in `fieldList`, the shape the crate already produces in `state::not_an_approval_team_arn` and `state::team_already_associated`.
