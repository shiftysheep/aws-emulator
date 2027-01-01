Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.pinpointsmsvoice#PinpointSMSVoice
Issue-Commit: b56ccf431e3b1b589e3f4c7b82504a7c6ba0da5c

# The authorization module's stated RULE says an unentitled account is always answered "Access Denied" "for every payload", which its own pass-role refusal and both event-destination handlers contradict

_Filed: 2026-12-31T20:54:48Z_
_Operation: UpdateConfigurationSetEventDestination | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `b56ccf431e3b1b589e3f4c7b82504a7c6ba0da5c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/ops/types/authorization.rs` is the single stated home of this service's authorization answer: its handlers wrap the one refusal that module returns and nothing else decides a 403 here. Its RULE paragraph states that an account that does not hold the legacy-surface entitlement is answered "HTTP 403 with the error code `AccessDeniedException` and the message `Access Denied` ... whatever else the request carried", concluding that the refusal is "the same for every payload".

That is not what the module does, and not what the handlers under it do. The same file declares a SECOND authorization message (`CROSS_ACCOUNT_PASS_ROLE_MESSAGE` = "Cross-account pass role is not allowed.") and states, 25 lines below the RULE paragraph, that the pass-role decision is reached "for every account, entitled or not, and ahead of [`resource_scope_denial`]". `UpdateConfigurationSetEventDestination` and `CreateConfigurationSetEventDestination` both call `pass_role_denial(&definition)` BEFORE they ever reach `resource_scope_denial`, so an UNENTITLED account that sends an `EventDestinationDefinition` carrying another account's IAM role ARN is answered the cross-account sentence, not "Access Denied" — i.e. for an unentitled account the message IS payload-dependent, the exact opposite of the RULE paragraph's conclusion.

The wire behaviour is correct and is pinned by `tests/all/legacy_surface_authorization.rs`, whose own rule doc says the cross-account refusal is answered "whatever the account's own entitlement". The defect is that the module's RULE paragraph — the one place a maintainer reads to learn what this service answers an unentitled caller — states a rule the code under it breaks, and states it as an absolute ("the same for every payload"). A maintainer taking that paragraph at face value would "simplify" the module by hoisting `resource_scope_denial` ahead of `pass_role_denial` (or by folding the second message away), which would change the response of every pinned cross-account row for an unentitled account. Correcting the RULE paragraph to carve out the pass-role case — as the ORDERING paragraph already does — leaves every response and every existing test unchanged.

## Evidence

The rule, services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/ops/types/authorization.rs:6-13:

    //! RULE: this API's RESOURCE-SCOPED actions (every action on a configuration set, on an
    //! event destination, or on a voice call) are authorized only for an account that holds
    //! the entitlement for this legacy surface. For an account that does not, the service
    //! answers HTTP 403 with the error code `AccessDeniedException` and the message
    //! `Access Denied`, before it looks the named resource up and whatever else the request
    //! carried — so the refusal is the same for a name that exists and one that never did,
    //! and the same for every payload.

The same file's second message, authorization.rs:46-50:

    /// The message the refusal carries instead when what the request hands over is a role
    /// ANOTHER account holds. Fixed text too — it names no ARN — but a different sentence,
    /// because the two refusals are different failures: this one a caller fixes by passing a
    /// role of its own account, the other it cannot fix at all.
    const CROSS_ACCOUNT_PASS_ROLE_MESSAGE: &str = "Cross-account pass role is not allowed.";

and the same file saying the payload decides it first, authorization.rs:74-78:

    /// `iam:PassRole` is granted by the account that HOLDS the role, so a role of another
    /// account is one no principal of this account can hand to a service, whatever else is
    /// true of the request — which is why this is decided for every account, entitled or not,
    /// and ahead of [`resource_scope_denial`]

The handler that proves the ordering, src/ops/update_configuration_set_event_destination.rs:175-199 (the payload-dependent refusal is returned before the entitlement decision is even reached):

            // AUTHORIZATION (the more specific of the two decisions): a destination that
            // publishes through an IAM role hands that role to this service, which no
            // principal of this account may do with a role another account holds — so that is
            // answered here, ahead of the entitlement decision below and ahead of any lookup.
            if let Some(denied) = super::types::authorization::pass_role_denial(&definition) {
                return Err(denied);
            }
            ...
            if let Some(denied) = super::types::authorization::resource_scope_denial(&store) {
                return Err(denied);
            }

and the identical pair in src/ops/create_configuration_set_event_destination.rs:214-240.

The two refusals carry the same code and status but different sentences — authorization.rs:142-161:

    pub fn access_denied<E>() -> crate::scaffolded::Scaffolded<E> {
        crate::scaffolded::Scaffolded::service_failure(ACCESS_DENIED_CODE, ACCESS_DENIED_STATUS, ACCESS_DENIED_MESSAGE)
    }
    ...
    pub fn cross_account_pass_role<E>() -> crate::scaffolded::Scaffolded<E> {
        crate::scaffolded::Scaffolded::service_failure(ACCESS_DENIED_CODE, ACCESS_DENIED_STATUS, CROSS_ACCOUNT_PASS_ROLE_MESSAGE)
    }

Test coverage (which pins the behaviour, i.e. the code is right and the RULE paragraph is wrong) — tests/all/legacy_surface_authorization.rs:693-705:

    /// RULE: an IAM role ANOTHER account holds is one no principal of this account may hand to
    /// this service, so an event destination that passes one is refused with the authorization
    /// code and status and the sentence for that failure — whatever the account's own
    /// entitlement, and whether or not the resources named exist.
    ...
        /// The sentence this refusal carries, which is not the one the entitlement decision
        /// carries: a caller can act on this one.
        const CROSS_ACCOUNT: &str = "Cross-account pass role is not allowed.";

with rows at :711-768 asserting `CROSS_ACCOUNT` for a cross-account role and `DENIED_MESSAGE` ("Access Denied") only for the control rows that pass no other account's role — so the same unentitled account gets two different messages depending on the payload.

## Steps to Reproduce

1. Open services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/ops/types/authorization.rs and read the RULE paragraph at lines 6-13: an unentitled account is answered "the message `Access Denied` ... whatever else the request carried — so the refusal is ... the same for every payload".
2. Read lines 46-50 and 74-78 of the SAME file: a second fixed sentence ("Cross-account pass role is not allowed.") that is "decided for every account, entitled or not, and ahead of [`resource_scope_denial`]".
3. Read src/ops/update_configuration_set_event_destination.rs:179-181 and :197-199 (and the identical pair in src/ops/create_configuration_set_event_destination.rs:218-220 / :238-240): `pass_role_denial(&definition)` returns before `resource_scope_denial(&store)` is ever called, so for an unentitled account the definition's payload selects the sentence.
4. Confirm on the wire: with `legacy_surface_entitled` left at its default `false`, PUT /v1/sms-voice/configuration-sets/<set>/event-destinations/<dest> with EventDestination{CloudWatchLogsDestination:{IamRoleArn:"arn:aws:iam::123456789012:role/voice-logs"}} answers 403 AccessDeniedException with "Cross-account pass role is not allowed.", while the same unentitled request carrying EventDestination{Enabled:true} answers 403 AccessDeniedException with "Access Denied" — two messages for one account, which the RULE paragraph says cannot happen.
5. Check tests/all/legacy_surface_authorization.rs:693-768: the suite pins exactly that split with a stated reason, so the code is correct and only the RULE paragraph's absolute wording is wrong; `cargo test -p service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice` passes either way because no assertion reads that paragraph.
