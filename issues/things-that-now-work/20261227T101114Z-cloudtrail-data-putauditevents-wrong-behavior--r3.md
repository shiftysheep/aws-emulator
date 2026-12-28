Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.cloudtraildata#CloudTrailDataService
Issue-Commit: 7eb41f2d50c5fac9c1e2886826dea6e49096a683

# An explicit Deny in a channel's resource policy is honoured across the account boundary and ignored for a channel of this account

_Filed: 2026-12-27T10:11:14Z_
_Operation: PutAuditEvents | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `7eb41f2d50c5fac9c1e2886826dea6e49096a683`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The channel's resource-based policy is read twice in this crate, by two paths that disagree about what a `Deny` statement in it means.

* The authorization gate reads the attached document through `attached_policy_decision` and refuses the call outright on `Decision::Denied` ("A statement of that policy denies it outright, which no grant lifts"). But `foreign_account_denial` — the ONLY caller of that helper — returns early for a channel whose ARN names this emulator's own account, so that helper never runs for an in-account channel.
* The handler's own consultation of the same document is `Channel::accepts_external_id`, which asks `service_common::iam_authorization::key_value_satisfies_grants`. That shared helper reads only statements whose `Effect` is `Allow`, says so in its own doc, and answers `true` when no grant conditions on the external-id key at all.

So for a channel of this account carrying a policy that denies `cloudtrail-data:PutAuditEvents`, the handler consults the document only for an external-id condition, finds no conditioned grant, treats the channel as asking nothing of the request, ingests the batch and answers HTTP 200 — persisting events into the channel's ingest log. Changing nothing but the ARN's account segment makes the very same document refuse the very same call. That contradicts the IAM order this crate's own authorization module states for every document it can read, and leaves the `Deny` branch of the attached-policy reading reachable only from across the account boundary. The helper the in-account path skips (`attached_policy_decision`) already exists in this crate; nothing admits or justifies the asymmetry for a deny.

## Evidence

Side 1 — the rule this crate states for a readable document, services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/service/authorization.rs:325-326:
```
/// IAM's order: an explicit `Deny` in a document that CAN be read refuses the request
/// whatever else the principal carries; otherwise a grant is needed, which a caller this
```
and the path that applies it to the CHANNEL's attached document, authorization.rs:462-468:
```
        // A statement of that policy denies it outright, which no grant lifts.
        Decision::Denied => Some(iam::not_authorized_by_identity_policy(
            &caller.arn,
            action,
            resource,
            iam::RESOURCE_POLICY_EXPLICIT_DENY,
        )),
```

Side 2 — that path is unreachable for a channel of this account, authorization.rs:452-457:
```
    let crate::state::ChannelRef::Arn(arn) = crate::state::parse_channel_ref(resource)? else {
        return None;
    };
    if arn.account_id == ::engine::emulator_account_id() {
        return None;
    }
```

Side 3 — the handler's only consultation of the channel's policy, services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/ops/put_audit_events.rs:737-745:
```
        if !channel.accepts_external_id(input.external_id.as_deref()) {
            record_access(
                ctx,
                &input.channel_arn,
                CHANNEL_INSUFFICIENT_PERMISSION_CODE,
                "externalId is absent or does not match the channel's resource policy",
            );
            return Err(channel_insufficient_permission());
        }
```
which reads the document only through grants, services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/state.rs:346-356:
```
    pub fn accepts_external_id(&self, supplied: Option<&str>) -> bool {
        let Some(document) = self.resource_policy.as_deref() else {
            return true;
        };
        ::service_common::iam_authorization::key_value_satisfies_grants(
```
and the shared helper confirms a `Deny` is not its business, services/common/src/iam_authorization.rs:1146-1158 and 1123-1126:
```
        let grants = statement["Effect"]
            .as_str()
            .unwrap_or_default()
            .eq_ignore_ascii_case("Allow");
        if !grants || !names_action(statement, action) || !names_condition_key(statement, key) {
            continue;
        }
```
```
/// The `Principal` and `Resource` elements are NOT read: the question is what the document
/// attached to one resource asks of this key, not whether a particular principal is granted —
/// which is [`resource_decision`], and which a caller asks alongside this where the grant
/// itself is in question.
```

Test coverage: the crate already has the exact document for this case and exercises it only across the account boundary — services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/tests/all/channel_arn_refusals.rs:955-973:
```
/// A policy that grants the ingest and then denies it: an explicit deny no grant lifts.
fn grant_then_deny(arn: &str) -> String {
```
while the same-account control at channel_arn_refusals.rs:1253-1265 attaches `grant_to_everyone` (an ALLOW) and asserts HTTP 200, so no test pins the in-account behaviour of a DENY:
```
    // The control, holding everything but the ARN's ACCOUNT segment fixed: the SAME policy on
    // a channel of the caller's OWN account is a channel it owns, which is served and whose
    // ingest log holds what it accepted
```

## Steps to Reproduce

1. Register a channel of this emulator's own account: `Channel::from_arn(&channel_arn("bbbbbbbb-cccc-dddd-eeee-ffffffffffff"), "Custom")`, exactly as the control at tests/all/channel_arn_refusals.rs:1257-1259 does.
2. Attach the crate's own grant-then-deny document through the control-plane seam: `set_channel_resource_policy(engine, &arn, Some(grant_then_deny(&arn).as_str()))` (tests/all/channel_arn_refusals.rs:955-973).
3. Call `PutAuditEvents?channelArn=<arn>` with one well-formed audit event, signed by a caller whose identity policy allows `cloudtrail-data:PutAuditEvents`.
4. Observe HTTP 200 and the event in the channel's ingest log: `Channel::accepts_external_id` returned `true` because the document carries no grant conditioning on `sts:ExternalId`, and no path ever asked `attached_policy_decision` what the document says.
5. Change ONLY the ARN's account segment to another account, attach the same document, and repeat: the request is now refused by the gate with the clause `with an explicit deny in a resource-based policy` (authorization.rs:462-468), proving the same document is decided two different ways depending on the account field alone.
