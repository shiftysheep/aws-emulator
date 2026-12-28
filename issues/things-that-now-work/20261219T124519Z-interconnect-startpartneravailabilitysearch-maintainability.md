Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.interconnect#Interconnect
Issue-Commit: ef583079c430fef1adcf8d33a392a9538b60e769

# The @idempotencyToken replay verdict is decided twice, once per allocating handler, although every other shared verdict in this crate travels through one judgement

_Filed: 2026-12-19T12:45:19Z_
_Operation: StartPartnerAvailabilitySearch | Class: maintainability_

> _Note: this issue was identified against the code base at commit `ef583079c430fef1adcf8d33a392a9538b60e769`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate has exactly one rule for a `clientToken` that already allocated a resource: resolve what the token names in the Region the request addressed, compare the repeat against the request that token was first used with, REPLAY the allocated resource when they are the same request, and REFUSE naming the token and the resource it allocated when they differ. That three-way verdict is written out twice — once inside `CreateConnection`'s `judge_against_store` and once inline in `StartPartnerAvailabilitySearch::handle` — so the two copies can drift over which direction the branch takes (replay vs. refuse) and over which of the two outcomes a resolved-but-different token gets.

That is the only verdict in this crate that is NOT factored into one judgement plus a per-operation refusal channel. Every other shared verdict already is: `judge_cursor`, `judge_tag_write`, `judge_tag_keys`, `judge_attach_point_value`, `judge_attach_point_in_store`, `judge_bandwidth_availability`, `judge_activation_key`, `judge_connection_arn`, `environment_in_region_or_refuse` — each stated once in `state.rs` over a `*Refusal` trait, with the handler supplying only which variant of its own error channel the refusal travels in. The data each replay compares (the request-owned members an `IdempotentCreate` keeps vs. the stored search record, which `StoredSearch`'s own doc says IS the request) and the sentence each refusal carries legitimately differ per resource; what is duplicated is the branch over the resolved token, which is what a shared judgement would own.

Responses and messages stay byte-identical under the fix: the shared judgement would answer "replay this" / "refuse, worded by the caller's own message builder" / "nothing resolved, go on and allocate", and each handler keeps its own wording (`client_token_reused_message` / `search_token_reused_message`) and its own error variant.

## Evidence

Copy 1 — `services/service-com-amazonaws-interconnect-interconnect/src/ops/create_connection.rs:302-317`:
```rust
        if let Some(token) = input.client_token.as_deref() {
            if let Some((created, stored)) = store.idempotent_create_in(region, token) {
                if !created.matches(input) {
                    return Err(CreateConnectionErrorModeled::InterconnectValidationException(
                        InterconnectValidationException {
                            message: crate::state::client_token_reused_message(
                                token,
                                &created.connection_id,
                            ),
                        },
                    )
                    .into());
                }
                return Ok(StoreVerdict::Replay(stored.connection.clone()));
            }
        }
```

Copy 2 — `services/service-com-amazonaws-interconnect-interconnect/src/ops/start_partner_availability_search.rs:193-221`:
```rust
        if let Some(token) = input.client_token.as_deref() {
            let replay = store.search_for_token(&region, token).map(|(id, stored)| {
                (
                    id.clone(),
                    stored.address.clone(),
                    crate::state::partner_availability::address_eq(&stored.address, &searched)
                        && stored.bandwidth == input.bandwidth,
                )
            });
            if let Some((id, address, same_request)) = replay {
                if !same_request {
                    return Err(
                        StartPartnerAvailabilitySearchErrorModeled::InterconnectValidationException(
                            InterconnectValidationException {
                                message:
                                    crate::state::partner_availability::search_token_reused_message(
                                        token, &id,
                                    ),
                            },
                        )
                        .into(),
                    );
                }
                return Ok(StartPartnerAvailabilitySearchOutput {
                    id,
                    canonical_address: address,
                });
            }
        }
```

The convention both copies stand outside of — `services/service-com-amazonaws-interconnect-interconnect/src/state.rs:2664-2678`:
```rust
/// The refusal a PAGE-CURSOR verdict can call for, in the error channel of the listing
/// that asked for it.
///
/// Every operation of this service carries its own modelled error enum, so the rule
/// deciding WHICH refusal a verdict about a `nextToken` calls for and what it says lives
/// once — in [`judge_cursor`] — and a paginated operation supplies only this: which
/// variant of its own channel that refusal travels in. A listing therefore cannot
/// classify or word this refusal differently from its neighbour.
pub trait CursorRefusal: Sized {
```

Both stores already expose the resolution half through one spelling, so only the verdict is unshared: `state.rs:536` `pub fn idempotent_create_in(&self, region: &str, token: &str) -> Option<(&IdempotentCreate, &StoredConnection)>` and `state/partner_availability.rs:626` `pub fn search_for_token(&self, region: &str, token: &str) -> Option<(&String, &StoredSearch)>`.

Test coverage that pins both copies (and must stay unchanged):
- `tests/all/create_connection_client_token_replay.rs:195` `a_repeated_client_token_is_judged_on_every_caller_owned_member`
- `tests/all/partner_availability_search.rs:776` `a_repeated_start_under_one_client_token_starts_one_search`
- `tests/all/region_scoped_connections.rs:419` `a_client_token_replays_only_within_the_region_it_was_sent_to`
- `tests/all/request_faults_precede_resource_verdicts.rs:703` ("a clientToken that already created another connection")
- `tests/all/client_refusals_carry_the_envelope.rs:234` ("CreateConnection replaying a clientToken differently")

## Steps to Reproduce

1. Open `services/service-com-amazonaws-interconnect-interconnect/src/ops/create_connection.rs` at lines 302-317 and read the `clientToken` branch: resolve the token, `!created.matches(input)` -> `InterconnectValidationException` worded by `client_token_reused_message(token, id)`, otherwise replay the allocated resource.
2. Open `services/service-com-amazonaws-interconnect-interconnect/src/ops/start_partner_availability_search.rs` at lines 193-221 and read the same branch over `search_for_token`: `!same_request` -> `InterconnectValidationException` worded by `search_token_reused_message(token, id)`, otherwise replay the allocated resource.
3. Compare with any other shared verdict of this crate — e.g. `crate::state::judge_cursor` (`state.rs:2694`) over the `CursorRefusal` trait (`state.rs:2672`), or `judge_tag_write` (`state.rs:2001`) over `TagInputRefusal` — where the verdict is stated once and each handler supplies only the error variant it travels in.
4. Observe that the idempotent-replay verdict is the one such rule the crate decides per handler, so the two branches can drift (e.g. a future change that makes a resolved-but-different token replay rather than refuse would have to be made twice).
5. Run `cargo test -p service-com-amazonaws-interconnect-interconnect` and note that `create_connection_client_token_replay.rs` and `partner_availability_search.rs` each pin one copy, so a shared judgement must leave both suites passing unchanged.
