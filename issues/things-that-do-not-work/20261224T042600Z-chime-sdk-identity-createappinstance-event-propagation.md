Issue-Severity: MEDIUM
Issue-Gap-Class: event-propagation
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: 1f0e0092b1980e8413da5667d2f56f02b5393123

# The app-instance resource KINDS are published in the shared tag directory only by a create, never as the service is mounted, so before the first create a sibling serving /tags treats every ARN of this service as a live, untagged resource

_Filed: 2026-12-24T04:26:00Z_
_Operation: CreateAppInstance | Class: event-propagation_

> _Note: this issue was identified against the code base at commit `1f0e0092b1980e8413da5667d2f56f02b5393123`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states only HALF of the owner-side protocol of the Amazon Chime family's shared ARN-keyed tag directory (`service_common::chime_tags::ChimeTagDirectory`).

The three creates (`CreateAppInstance`, `CreateAppInstanceUser`, `CreateAppInstanceBot`) all go through `crate::state::publish_created_resource`, which calls `ChimeTagDirectory::publish_live_resource(resource_arn, absent_resource_refusal)` — that records the ARN as live AND, as a side effect, registers the resource KIND (`app-instance`, `app-instance/user`, `app-instance/bot`) with this service's refusal. Nothing in the crate ever calls `ChimeTagDirectory::publish_resource_kind`, which the directory documents as the half "the owning member states as it is MOUNTED".

Consequence, exactly as the directory's own documentation spells it out: until the FIRST create of a given kind has run in a process, that kind has no publication, so a family member other than this one serving the shared `/tags` routes (any `/tags` request addressed to a sibling's endpoint host, e.g. `messaging-chime.<region>.amazonaws.com`) has nothing to read for the ARN and takes it at its word. A `TagResource` naming `arn:aws:chime:<region>:<account>:app-instance/<uuid>` that nobody ever created is then answered 204 and `ListTagsForResource` reports the tag back — while this service's own endpoint refuses the very same ARN. The same hole exists per kind: an emulator that holds an `AppInstance` but no `AppInstanceUser` still has no `app-instance/user` publication, so `<instance>/user/nobody` is served as a live, untagged user by a sibling.

The gap is the mirror image of the rule the create handler's own comment states, and the state it leaves is precisely "the state a client that created nothing is in" — the wording this crate's own test uses when it makes the mount-time publication on a sibling's behalf.

## Evidence

1) The rule this crate's own create states, and which only holds once a create has run — `services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/create_app_instance.rs:280-283`:

    // The PUBLICATION is what makes an `app-instance` ARN this service never minted earn
    // this service's own refusal from whichever family member serves a tagging call naming
    // it: that member cannot read this store, so without the record it takes the ARN at its
    // word and reports an instance nobody created as a live, untagged one.

(the same sentence is repeated at `src/ops/create_app_instance_user.rs:339-346` and `src/ops/create_app_instance_bot.rs:323-326`).

2) The directory API documents the exact hole left by publishing only from a create — `services/common/src/chime_tags.rs:531-537` (`ChimeTagDirectory::publish_resource_kind`):

    /// What the owning member states as it is MOUNTED, because which kinds it mints is a fact
    /// about the member and not about what a caller has done with it: a publication made only
    /// by a create speaks for an absent ARN of its kind only once some OTHER resource of that
    /// kind exists, so until the first create every ARN of the kind is still taken at its word
    /// and a sibling serving the family's shared tagging routes reports a resource nothing was
    /// ever created at as a live, untagged one — which is exactly the state a client that
    /// created nothing is in.

3) This crate KNOWS the mount-time half exists and exercises it — for a sibling's kind, never for its own — `services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/tests/all/owners_published_refusal.rs:135-141`:

    // The sibling states the kind it owns, exactly as a mounted owner does — before any
    // resource of it exists, which is the state a client that created nothing is in.
    emulator
        .engine()
        .state::<ChimeTagDirectory>()
        .lock()
        .publish_resource_kind(SIBLING_KIND, refusal);

4) Proof the call is absent from this crate's source: a repo-wide grep for `publish_resource_kind` matches only `services/common/src/chime_tags.rs`, `services/service-com-amazonaws-chimesdkmediapipelines-chimesdkmediapipelinesservice/src/state/tag_directory.rs:78` and the chimesdkidentity TEST above — never this crate's `src/`. `src/service.rs:115-123` (`EmulatedService::new`) builds the entry and the reported operation and touches no directory:

    pub fn new(engine: Arc<Eng>) -> Self {
        Self {
            entry: RequestIdEnvelopeDefinition::reporting(
                crate::ServiceDefinition::new(engine),
                report_request_id,
            ),
            reported: RequestIdReportedOperation::new(report_request_id),
        }
    }

5) The serving half that has nothing else to read — `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/tag_resource.rs:217`:

    let withdrawn = directory.lock().withdrawn_refusal(&input.resource_arn);

and this service's own routing that hands a `/tags` request addressed to a sibling's host to that sibling — `src/service.rs:174-177` calls `service_common::chime_family::claims_shared_tagging_space(parts, OWN_ENDPOINT_PREFIX)`, which `services/common/src/chime_family.rs:178-181` restricts to `CHIME_FAMILY_TAGGING_ENDPOINT` (`identity-chime`) only for a request that names no family endpoint host.

Test coverage: `tests/all/owners_published_refusal.rs` pins this protocol only in the direction where a SIBLING is the owner; no test in this crate pins that this service's own kinds are published before its first create. `src/ops/create_app_instance.rs` tests (`the_create_holds_one_shared_directory_at_a_time`) and `tests/all/published_identity_resource_kinds.rs` exercise the publication only after a create has run.

## Steps to Reproduce

1. Mount chime-sdk-identity and chime-sdk-messaging on ONE shared `InMemoryEngine` behind the production `MultiServiceRouter`.
2. Create nothing at all.
3. POST a `TagResource` to the MESSAGING endpoint host (`messaging-chime.us-east-1.amazonaws.com`), path `/tags?operation=tag-resource`, body `{"ResourceARN":"arn:aws:chime:us-east-1:000000000000:app-instance/11111111-2222-4333-8444-555555555555","Tags":[{"Key":"env","Value":"dev"}]}` — it is answered 204, and a `GET /tags?arn=<same ARN>` on that host reports the tag back, i.e. an app instance nobody created is reported as a live, untagged resource.
4. Send the same `TagResource` to this service's own endpoint (no family host, so `identity-chime` claims it): it is refused 400 `BadRequestException` with `Code: "NotFound"` and `Message: "resource arn:… does not exist"` — the two members answer one ARN two different ways.
5. Variant per kind: now `CreateAppInstance` once (no users), then tag `<the instance ARN>/user/nobody` through the messaging host — still served 204, because the `app-instance/user` kind is published only by the first `CreateAppInstanceUser`.
6. Repeat step 3 after one `CreateAppInstance` has run: the same call is now refused, showing the verdict depends on whether a create has happened rather than on the ARN.
