Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: 7a373dd72ab6e7fd4b8ea50bc13f6bf486bb7c5d

# MAX_IDEMPOTENCY_TOKENS' doc says the map is bounded by "the two caps above" while its own expression multiplies three, omitting the bot create that writes into it

_Filed: 2026-12-28T04:48:43Z_
_Operation: CreateAppInstanceBot | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `7a373dd72ab6e7fd4b8ea50bc13f6bf486bb7c5d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`MAX_IDEMPOTENCY_TOKENS` is the structural ceiling on the `idempotency` map, and its doc is the crate's statement of WHY that map stays bounded: "That map's size is already one entry per LIVE resource, which the two caps above bound: an entry is written only where a create actually minted a new resource (`insert_user` refuses to overwrite a live ARN, and an instance ARN is a fresh uuid), and it is released again when that resource is deleted."

The expression directly under that sentence multiplies THREE caps, not two — `MAX_APP_INSTANCES * (1 + MAX_APP_INSTANCE_USERS + MAX_APP_INSTANCE_BOTS)` — and the justification enumerates only two of the three creates that record a token. `CreateAppInstanceBot` is the third: it calls `record_idempotency` on every create that stands, and the reason its entries cannot pile up on one live resource is the same as an instance's (a bot ARN carries a freshly minted uuid, which is why `InsertBot` has no already-exists arm at all), while `remove_bot` releases the entry again. So the one place a reader goes to learn "which creates write into this map, and which caps bound it?" names two of the three writers and miscounts the caps its own formula uses — and the omitted writer is the per-instance term `MAX_APP_INSTANCE_BOTS` that the formula adds.

## Evidence

The claim and the expression under it — services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state.rs:150-160:
```
/// The ceiling on
/// [`idempotency`](ComAmazonawsChimesdkidentityChimeidentityserviceState::idempotency).
///
/// That map's size is already one entry per LIVE resource, which the two caps above
/// bound: an entry is written only where a create actually minted a new resource
/// (`insert_user` refuses to overwrite a live ARN, and an instance ARN is a fresh
/// uuid), and it is released again when that resource is deleted. This constant is
/// the structural ceiling that keeps the map bounded even if a future create path
/// records a token without minting anything: past it, a token is not recorded.
pub const MAX_IDEMPOTENCY_TOKENS: usize =
    MAX_APP_INSTANCES * (1 + MAX_APP_INSTANCE_USERS + MAX_APP_INSTANCE_BOTS);
```
The caps that precede it are four, not two — src/state.rs:135 `pub const MAX_APP_INSTANCES: usize = 100;`, src/state.rs:138 `pub const MAX_APP_INSTANCE_USERS: usize = 500;`, src/state.rs:142 `pub const MAX_APP_INSTANCE_BOTS: usize = 100;`, src/state.rs:148 `pub const MAX_APP_INSTANCE_USER_ENDPOINTS: usize = 100;`.

The third create that writes into the map, which the justification omits — src/ops/create_app_instance_bot.rs:353-360:
```
        // The bot is stored either way; at the structural token ceiling the token is
        // simply not recorded, so the map cannot grow past it.
        let _recorded = state.record_idempotency(
            Self::NAME,
            &input.client_request_token,
            &arn,
            &fingerprint,
        );
```
and the reason its entries cannot duplicate a live resource, which is the instance's reason rather than `insert_user`'s — src/state.rs:338-349:
```
/// What [`ComAmazonawsChimesdkidentityChimeidentityserviceState::insert_bot`] did, so
/// the handler maps each outcome to the error the model declares for it. The variants
/// mirror [`InsertUser`]'s, minus the already-exists case: a bot ARN carries a freshly
/// minted id rather than one the caller chose, so it cannot collide with a stored bot.
```
and the release the doc's last clause names — src/state.rs:605-614 `pub fn remove_bot(&mut self, bot_arn: &str) -> Option<AppInstanceBotRecord>` calling `self.forget_idempotency_for(&[bot_arn]);`.

A grep confirms the three writers: `grep -n 'record_idempotency' services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/*.rs` matches create_app_instance.rs:317, create_app_instance_user.rs:374 and create_app_instance_bot.rs:355.

Test coverage of the behaviour (which is correct and must not change): tests/all/token_reuse_and_deleted_refusals.rs pins the replay and release of a create token across all three creates, and tests/all/app_instance_bots.rs the bot create itself.

## Steps to Reproduce

1. Read services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state.rs:150-160 — the doc states the map is bounded by "the two caps above" and justifies it with `insert_user` and the instance's fresh uuid only
2. Read the expression on the two lines beneath it — `MAX_APP_INSTANCES * (1 + MAX_APP_INSTANCE_USERS + MAX_APP_INSTANCE_BOTS)` — three caps, and four caps precede the constant (src/state.rs:135, :138, :142, :148)
3. grep -n 'record_idempotency' services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/*.rs — three creates write into the map: create_app_instance.rs:317, create_app_instance_user.rs:374, create_app_instance_bot.rs:355
4. Read src/state.rs:338-349 and :605-614 — a bot's entry cannot duplicate a live resource because its ARN is a fresh uuid (not because of `insert_user`), and `remove_bot` releases it
5. Expected (by the doc's own accounting): the sentence names the caps its expression multiplies and the creates that write the entries it bounds. Actual: it says two caps where the expression uses three, and omits `CreateAppInstanceBot` and the `MAX_APP_INSTANCE_BOTS` term from the enumeration
