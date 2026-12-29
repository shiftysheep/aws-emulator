Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: 073a12ac6dd4dd142d66c4efdf58e9560f0baf0a

# The tagging round-trip asserts it covers "both resource kinds this service mints", while the crate states this service mints three

_Filed: 2026-12-28T20:19:33Z_
_Operation: TagResource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `073a12ac6dd4dd142d66c4efdf58e9560f0baf0a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/resource_tagging.rs`'s `tags_round_trip_through_the_shared_tagging_routes` mints one `AppInstance` and one `AppInstanceUser` per row and comments that those are "Both resource kinds this service mints, so the rule is pinned over the resource as well as over the tags."

This crate states the opposite in the one place that owns that question: `crate::state::owned_resource_kinds()` returns THREE kinds and its doc enumerates them as "the app instance itself (`app-instance/<id>`) and its two identity children (`…/user/<id>`, `…/bot/<id>`)" — and that function is what `publish_owned_resource_kinds` hands the family's shared tag directory at mount, so it is exactly the set of kinds a tagging call of this service can address. The two suites dedicated to that publication both say "this service's three kinds". The same test file knows it too: it carries a `bot_with_tags` helper and its own `every_create_that_carries_tags_resolves_fingerprints_and_writes_them_one_way` drives "all three creates that carry a `Tags` member".

The loop's own coverage choice (instance + user) is a scope decision and may stand; what is wrong is the reason stated for it. A reader auditing "is the tagging merge/untag/list round trip pinned over every resource kind a tagging call of this service can address?" is told by the comment that it is, because this service mints two kinds — and the crate's own statement of those kinds says three, with the `AppInstanceBot` kind the comment implicitly denies exists being one a tagging call reaches through the same three routes.

## Evidence

The claim — services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/tests/all/resource_tagging.rs:203-210 (inside `tags_round_trip_through_the_shared_tagging_routes`, declared at :142):
```
        // Both resource kinds this service mints, so the rule is pinned over the resource
        // as well as over the tags.
        let instance = emulator
            .app_instance("tagging", &format!("tok-tag-{index}"))
            .await;
        let user = emulator
            .user(&instance, &format!("u{index}"), &format!("tok-tag-{index}-u"))
            .await;
```

The crate's own statement of the kinds it mints — src/state/tagging_arn.rs:334-351:
```
/// The resource KINDS this service MINTS, as the family's shared directory keys a publication
/// by: the resource TYPE each of this service's ARNs carries, with the child SEGMENT an
/// identity hangs off its app instance under, and no part of any id.
///
/// Read off the crate's own statements of that space
/// ([`super::names_identity_resource`] reads the same three tokens), so a kind published here
/// and an ARN this service mints cannot spell the space differently: the app instance itself
/// (`app-instance/<id>`) and its two identity children (`…/user/<id>`, `…/bot/<id>`).
...
pub fn owned_resource_kinds() -> [String; 3] {
    [
        APP_INSTANCE_RESOURCE_TYPE.to_string(),
        format!("{APP_INSTANCE_RESOURCE_TYPE}/{USER_SEGMENT}"),
        format!("{APP_INSTANCE_RESOURCE_TYPE}/{BOT_SEGMENT}"),
    ]
}
```

The two suites that own that publication agree it is three — tests/all/published_identity_resource_kinds.rs:22-23:
```
//! The table spans what the rule generalises over: which of this service's three kinds the ARN
//! names (the `AppInstance`, the `AppInstanceUser` and the `AppInstanceBot` under it), how it
```
and tests/all/mounted_identity_resource_kinds.rs:27-28:
```
//! The rows span what the rule generalises over: which of this service's three kinds the ARN
//! names (the `AppInstance` and the `AppInstanceUser` and `AppInstanceBot` under it), how it
```

And the same test file contradicts its own comment: tests/all/resource_tagging.rs:1404 `async fn bot_with_tags(` and tests/all/resource_tagging.rs:1763-1766 ("each row is driven through all three creates that carry a `Tags` member (`smithy_query(query=\"digest\")`: `CreateAppInstance`, `CreateAppInstanceUser` and `CreateAppInstanceBot`)").

Test coverage that must stay unchanged: `tags_round_trip_through_the_shared_tagging_routes` (resource_tagging.rs:142), `a_served_tag_listing_always_carries_the_tags_member` (:275), `every_create_that_carries_tags_resolves_fingerprints_and_writes_them_one_way` (:1768), and the `Tags`-member suite in src/ops/list_tags_for_resource.rs:351, whose own table already spans `Kind::Instance`, `Kind::User` and `Kind::Bot`.

## Steps to Reproduce

1. Read services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/tests/all/resource_tagging.rs:203 — "Both resource kinds this service mints, so the rule is pinned over the resource as well as over the tags."
2. Read lines 205-212 of the same file — the loop mints exactly two resources, an `AppInstance` and an `AppInstanceUser`, and iterates `[instance.as_str(), user.as_str()]`
3. Read src/state/tagging_arn.rs:345 — `pub fn owned_resource_kinds() -> [String; 3]`, whose doc at :334-344 names three kinds: the app instance and its `user` and `bot` children; it is the set `publish_owned_resource_kinds` (:370) states at mount, so it is the kinds a tagging call of this service can address
4. grep -n 'three kinds' services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/tests/all/*.rs — both publication suites say "this service's three kinds"
5. grep -n 'bot_with_tags\|all three creates' services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/tests/all/resource_tagging.rs — the same file mints bots (:1404) and states "all three creates that carry a `Tags` member" (:1763)
