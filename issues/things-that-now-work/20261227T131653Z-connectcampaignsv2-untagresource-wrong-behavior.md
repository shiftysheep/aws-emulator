Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: 4b7ea6bdb8cd2ae3dce433cd5e780b861b364a7f

# service.rs's media-type split claims every modelled front-door answer carries a modelled shape name, which error_type_locator.rs's own SerializationException contradicts

_Filed: 2026-12-27T13:16:53Z_
_Operation: UntagResource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `4b7ea6bdb8cd2ae3dce433cd5e780b861b364a7f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/service.rs`'s module header states the property that tells this service's TAG-tier refusals apart from everything its modelled front door answers: the tag tier is recognisable because it carries `BadRequestException`/`NotFoundException`, "neither of which is the name of any shape this service's model declares, where every answer of the modelled front door carries a modelled shape's name."

That last clause is false inside this same crate. `src/service/error_type_locator.rs` — the module the same header points at for which layer refused a request — documents and mounts a front-door answer whose error type is deliberately NOT a modelled shape name: a request that omits a `@required` member never becomes the operation's input, so the reading layer answers `x-amzn-errortype: SerializationException` with no modelled payload, and that module says in so many words that this type is "the name of no shape this service's model declares".

So the crate holds two contradictory statements about the same wire: service.rs says a non-modelled error code identifies the tag tier and nothing else; error_type_locator.rs says the modelled front door answers one too. `UntagResource` reaches it directly — its `tagKeys` is `@required` (`@httpQuery(tagKeys)`), so a request omitting it is answered by the reading layer with `SerializationException`, while `UntagResource`'s own tag-tier refusals (`tag_arn_bad_request` / `tag_arn_not_found`, reached through `store.tagged_campaign_mut(..)?` at `src/ops/untag_resource.rs:213`) are the ones the header is contrasting against.

Responses are correct today only because `announced_by_the_modelled_front_door` does not implement the rule as stated: it asks an ALLOW-LIST question (`client_error_naming_one_of(resp, &TAG_TIER_ERROR_CODES)`) rather than "is this code a modelled shape name?". The defect is that the header's stated justification for the split is wrong, so an edit that implements the discriminator the way the header describes it would re-announce the tag tier's media type and/or mis-classify the `SerializationException` answer — the one rule a reader of this seam has to trust.

## Evidence

Claim side — `services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/service.rs:57-66`:

```
//! This service's wire shows a SECOND announcer in front of that front door, and then which
//! layer answered decides the value: the refusals of its TAG operations are recorded under
//! the protocol's own `application/json`, and they are recognisable on the wire by the error
//! CODE they carry — `BadRequestException` and `NotFoundException`
//! ([`crate::state::TAG_BAD_REQUEST_CODE`], [`crate::state::TAG_NOT_FOUND_CODE`]), neither
//! of which is the name of any shape this service's model declares, where every answer of
//! the modelled front door carries a modelled shape's name.
```

Contradiction side — `services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/service/error_type_locator.rs:17-29`:

```
//! HTTP/1.1 400 Bad Request          # a required member the request does not carry
//! x-amzn-errortype: SerializationException
//!
//! {}
...
//! A required member the request does not carry never becomes the operation's input at all,
//! so the reading layer answers it: its own error type — the name of no shape this service's
//! model declares, which is what says the request got no further — and no modelled payload.
```

The same header at `src/service.rs:143-148` confirms that reading-layer answer belongs to the front door, not the tag tier: "Everything but a refusal the TAG tier answered is the front door's: its successes, the refusals its handlers raise in the model's own shapes, and the refusals the framework renders inside the walk, all of which the recorded wire announces under the awsJson 1.1 media type."

And the discriminator actually implemented does not test the stated property — `src/service.rs:149-151`:

```rust
fn announced_by_the_modelled_front_door(resp: &aws_smithy_runtime_api::http::Response) -> bool {
    !service_common::response_media_type::client_error_naming_one_of(resp, &TAG_TIER_ERROR_CODES)
}
```

`UntagResource`'s required member, from the model (`smithy_query(query="operation", operation="UntagResource")` / `OPERATIONS.md:245`): `tagKeys` (list<string>, len 0..50, @httpQuery(tagKeys), **required**) — so its absence is the reading-layer refusal above. Its tag-tier refusals come from `src/ops/untag_resource.rs:213` (`store.tagged_campaign_mut(&region, &input.arn)?`) via `src/state.rs:185-198` (`tag_arn_bad_request` / `tag_arn_not_found`).

Test coverage: `tests/all/response_media_type.rs` and `tests/all/double_encoded_refusal_document.rs` exercise the seam; no suite asserts the "every modelled front-door answer carries a modelled shape name" property, which is why the two statements could drift.

## Steps to Reproduce

1. Read `src/service.rs:57-66` and note the stated discriminator: the tag tier's refusals are the only answers whose error code is not the name of a shape this service's model declares, because "every answer of the modelled front door carries a modelled shape's name".
2. Read `src/service/error_type_locator.rs:17-29`, mounted by the very same header, and note it documents a front-door answer whose error type is `SerializationException` — stated there as "the name of no shape this service's model declares".
3. Send `DELETE /v2/tags/{arn}` for `UntagResource` with the `@required` `tagKeys` query parameter omitted: the reading layer answers 400 with `x-amzn-errortype: SerializationException` and an empty body — a modelled front-door answer carrying a code that is not a modelled shape name.
4. Compare with `src/service.rs:149-151`, where the discriminator is implemented as an allow-list over `TAG_TIER_ERROR_CODES` and not as the "is it a modelled shape name?" test the header describes, confirming the two statements of the same rule disagree.
