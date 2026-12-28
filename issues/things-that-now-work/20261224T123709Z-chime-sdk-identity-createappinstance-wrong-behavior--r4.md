Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: 626985c9b8a63671ebef054060449cc33abd28c9

# Publish this service's owned resource kinds in the shared tag directory at mount, not only from a create

_Filed: 2026-12-24T12:37:09Z_
_Operation: CreateAppInstance | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `626985c9b8a63671ebef054060449cc33abd28c9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This service is the OWNER of the `app-instance`, `app-instance/user` and `app-instance/bot` resource kinds in the Chime family's shared, ARN-keyed tag directory. The crate publishes a refusal for those kinds ONLY as a side effect of a successful create: `crate::state::publish_created_resource` is the single call site of `ChimeTagDirectory::publish_live_resource(..., absent_resource_refusal)`, and nothing in the crate ever calls `ChimeTagDirectory::publish_resource_kind`. Consequently, in a process where no `AppInstance`/`AppInstanceUser`/`AppInstanceBot` has been created yet, the shared directory carries NO publication for those kinds, so `withdrawn_refusal` answers `None` for every ARN of them — and a sibling Chime member that serves one of the family's shared `/tags` routes (it claims the space when the request names its own endpoint host) takes such an ARN at its word and reports a resource nobody ever created as a live, untagged resource (200 with an empty `Tags` list; `TagResource` 204), instead of this service's `NotFound` refusal.

That is exactly the failure the crate says the publication exists to prevent, and exactly the state the crate's own test calls out: "before any resource of it exists, which is the state a client that created nothing is in". The create-time publication cannot speak for an absent ARN of a kind until some OTHER resource of that kind exists, which is why the shared directory offers a mount-time `publish_resource_kind` for an owner to state the kinds it mints — a seam this crate leaves unused.

## Evidence

Rule stated in this crate, for a mounted owner:
- `services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/tests/all/owners_published_refusal.rs:135-141`: "// The sibling states the kind it owns, exactly as a mounted owner does — before any resource of it exists, which is the state a client that created nothing is in." followed by `.publish_resource_kind(SIBLING_KIND, refusal);`
- `services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/create_app_instance.rs:280-283`: "The PUBLICATION is what makes an `app-instance` ARN this service never minted earn this service's own refusal from whichever family member serves a tagging call naming it: that member cannot read this store, so without the record it takes the ARN at its word and reports an instance nobody created as a live, untagged one."
- `services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/tests/all/published_identity_resource_kinds.rs:12-15`: "that member cannot read this service's store: the publication is the only record that tells it an ARN of one of these kinds names nothing — so without it, an ARN this service refuses is taken at its word by a sibling and a resource nothing ever created is reported as a live, untagged one. One ARN has to earn ONE verdict whichever member serves the call."

Code that breaks it — the publication is made only from a create:
- `services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state/tagging_arn.rs:317`: `directory.publish_live_resource(resource_arn, absent_resource_refusal);` inside `publish_created_resource` (lines 305-325), the ONLY publication in the crate. `grep -rn 'absent_resource_refusal' src/` matches only `state/tagging_arn.rs` (definition at :239, use at :317, a unit test at :744) and the `pub use` in `src/state.rs:78`; `grep -rn 'publish_resource_kind' services/` matches `services/common/src/chime_tags.rs`, this crate's TEST `tests/all/owners_published_refusal.rs:141,189`, and the sibling crate `services/service-com-amazonaws-chimesdkmediapipelines-chimesdkmediapipelinesservice/src/state/tag_directory.rs:78` — never this crate's `src/`.

Why the mount-time half is required, from the shared directory the crate writes into:
- `services/common/src/chime_tags.rs:531-537` (`publish_resource_kind`): "What the owning member states as it is MOUNTED, because which kinds it mints is a fact about the member and not about what a caller has done with it: a publication made only by a create speaks for an absent ARN of its kind only once some OTHER resource of that kind exists, so until the first create every ARN of the kind is still taken at its word and a sibling serving the family's shared tagging routes reports a resource nothing was ever created at as a live, untagged one — which is exactly the state a client that created nothing is in."
- Corroboration from the family member that does it: `services/service-com-amazonaws-chimesdkmediapipelines-chimesdkmediapipelinesservice/src/state/tag_directory.rs:73-80`: "/// State the kinds this service mints in `directory`, with the refusal above — what the service does as it is MOUNTED" / `pub fn publish_owned_resource_kinds(...)`.

Test coverage today: `tests/all/published_identity_resource_kinds.rs` asserts the refusal only AFTER creating an instance, a user and a bot (lines 140-146), so the cold-start window is untested.

## Steps to Reproduce

1. Build an engine with the Chime SDK Identity emulator mounted and create NOTHING.
2. Read the shared directory the way the crate's own test helper does (`tests/all/published_identity_resource_kinds.rs:48-55`): `engine.state::<ChimeTagDirectory>().lock().withdrawn_refusal("arn:aws:chime:us-east-1:000000000000:app-instance/00000000-0000-4000-8000-000000000000")`.
3. Observe `None` — no owner refuses the ARN, so a sibling serving a `/tags` call for it reports a live, untagged resource.
4. Now call `CreateAppInstance` once, and repeat step 2 for the SAME absent ARN: `withdrawn_refusal` now answers `Some(Withdrawal { class: InvalidRequest, code: "NotFound", .. })`, i.e. the verdict for an ARN that never existed depends on whether an unrelated create has happened.
5. End to end: mount Chime SDK Identity next to another Chime SDK member on one engine, create nothing, and send `GET /tags?arn=<that app-instance ARN>` addressed at the sibling's endpoint host — the sibling answers 200 with an empty `Tags` list, while Chime SDK Identity's own endpoint answers 400 `NotFound` for the same ARN.
