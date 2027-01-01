Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcontactlens#AmazonConnectContactLens
Issue-Commit: 9fbcf170bae0f2924e7f2e445d2a2ddaa8de7cd8

# An InstanceId given as the instance's own ARN is interpolated raw into the judged contact ARN, producing a doubled ARN no scoped policy can match

_Filed: 2026-12-31T18:23:15Z_
_Operation: ListRealtimeContactAnalysisSegments | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `9fbcf170bae0f2924e7f2e445d2a2ddaa8de7cd8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The front door of this crate deliberately accepts an `InstanceId` in TWO forms — the bare instance GUID and that GUID prefixed by the instance's ARN — and `src/service/instance_id.rs` is the module that states both forms address the SAME Amazon Connect instance. The authorization stage then builds the resource it asks IAM about by interpolating the request's `InstanceId` string VERBATIM into `instance/{instance_id}/contact/{contact_id}`.

So when the caller addresses the instance by its ARN — a form the stage ahead explicitly resolves and lets through — the judged resource becomes

    arn:aws:connect:<region>:<account>:instance/arn:aws:connect:<region>:<account>:instance/<guid>/contact/<ContactId>

which is not "the ARN shape Amazon Connect gives a contact" that the same module's own doc declares the resource to be, and is not a string any statement scoped to that contact's real ARN can match. The consequence is that one caller with one set of policies is AUTHORIZED when it names the bare GUID and falls to IAM's default deny — 403 `AccessDeniedException` — when it names the instance's ARN for the very same contact, with the doubled ARN quoted back in the refusal sentence (`not_authorized` interpolates `resource`).

The same unnormalised string is also what keys the stored session and the rule-tag lookup in the handler (`src/ops/list_realtime_contact_analysis_segments.rs:546` and `:603`), so the two forms the front door calls one instance address two different state namespaces. Note that THAT symptom is currently pinned by a test row (`tests/all/refusal_stages.rs:1164-1171` expects 404 for the seeded contact under the instance's ARN), so the defect this issue asks to fix is the judged resource ARN; a fixer should decide the key question against that row rather than silently flip it.

## Evidence

The crate's own statement of what the judged resource is — `src/service/authorization.rs:46-49`:

    //! The resource is the CONTACT the request addresses, under the instance it names:
    //! `arn:aws:connect:<region>:<account>:instance/<InstanceId>/contact/<ContactId>` — the ARN
    //! shape Amazon Connect gives a contact. Both halves come from the REQUEST rather than from
    //! a stored session, ...

What it actually builds — `src/service/authorization.rs:121-127`:

    let instance_id = super::front_door::named(members, "InstanceId").unwrap_or_default();
    let contact_id = super::front_door::named(members, "ContactId").unwrap_or_default();
    ::engine::emulator_arn(
        action_prefix(ctx),
        &request_region(ctx),
        &format!("instance/{instance_id}/contact/{contact_id}"),
    )

The other side — the ARN form is an identifier of the instance, per `src/service/instance_id.rs:54-59`:

    /// Whether `id` addresses an Amazon Connect instance: the GUID an instance is identified
    /// by, on its own or as the resource of that instance's ARN (see the module docs).
    pub(super) fn resolves_to_instance(id: &str) -> bool {
        CONNECT_INSTANCE_ID.is_match(id)
    }

and `src/service/instance_id.rs:64-67`:

    const CONNECT_INSTANCE_ID_PATTERN: &str = concat!(
        r"^(arn:(aws|aws-us-gov):connect:[a-z]{2}-[a-z]+-[0-9]{1}:[0-9]{1,20}:instance/)?",
        r"[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$"
    );

and such a request is explicitly admitted past the stage — `tests/all/refusal_stages.rs:448-476`: "RULE: an `InstanceId` that IS an instance identifier clears that stage and is answered by the stage behind it ... The rows span the two forms the identifier takes." with the row `("the instance's own arn", format!("arn:aws:connect:{REGION}:000000000000:instance/{unknown}"), CONTACT, 404)`.

Test coverage: every IAM row builds its expectation from the BARE guid only — `tests/all/refusal_stages.rs:964` `let resource = judged_resource(INSTANCE, CONTACT);` and `:1098` `judged_resource(INSTANCE, contact)` — so the ARN-form resource string is pinned by nothing and the divergence is unobserved by the suite.

## Steps to Reproduce

1. Mount the service on a shared engine with the IAM and STS stores, seed an analysis session for (instance GUID `4cd1aa0d-1f2e-4b3c-8d4e-5f60718293a4`, contact `b5f87632-2a3b-4c5d-9e8f-0a1b2c3d4e5f`) through `state::put_session`.
2. Create an IAM user whose policy allows `connect:ListRealtimeContactAnalysisSegments` on exactly `arn:aws:connect:us-east-1:<account>:instance/4cd1aa0d-1f2e-4b3c-8d4e-5f60718293a4/contact/b5f87632-2a3b-4c5d-9e8f-0a1b2c3d4e5f` and nothing else.
3. POST /realtime-contact-analysis/analysis-segments signed with that user, body `{"InstanceId":"4cd1aa0d-1f2e-4b3c-8d4e-5f60718293a4","ContactId":"b5f87632-2a3b-4c5d-9e8f-0a1b2c3d4e5f"}` — the statement matches and the request is served.
4. Repeat with `"InstanceId":"arn:aws:connect:us-east-1:<account>:instance/4cd1aa0d-1f2e-4b3c-8d4e-5f60718293a4"` — a form `instance_id::resolves_to_instance` admits — and observe 403 `AccessDeniedException` whose message names `arn:aws:connect:us-east-1:<account>:instance/arn:aws:connect:us-east-1:<account>:instance/4cd1aa0d-.../contact/b5f87632-...`, i.e. an instance ARN nested inside the contact ARN, instead of the documented `instance/<InstanceId>/contact/<ContactId>` shape.
