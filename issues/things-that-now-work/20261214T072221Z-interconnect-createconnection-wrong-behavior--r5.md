Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.interconnect#Interconnect
Issue-Commit: f85eb88f358953654f39e69ac018568fff099c06

# The minted activationKey is inserted into the activation_keys index without the freeness check every other store-keying mint in this crate applies

_Filed: 2026-12-14T07:22:21Z_
_Operation: CreateConnection | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f85eb88f358953654f39e69ac018568fff099c06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateConnection` mints two server-owned values that become KEYS of a store map: the `ConnectionId` (key of `store.connections`) and the `ActivationKey` (key of `store.activation_keys`). The connection id is drawn in a bounded re-roll loop that skips a candidate the store already holds, and a store that cannot yield a free one is answered with `InterconnectServerException` rather than by overwriting a record. The activation key is drawn once, with no such check, and inserted with `BTreeMap::insert` — which REPLACES an existing entry.

The sibling handler `StartPartnerAvailabilitySearch` applies exactly the connection-id rule to its own full-UUID identifier (`new_search_id`, which is literally `new_shared_id`, the same mint an activation key is a case-folded form of): it re-rolls against `store.searches` a bounded number of times and refuses with a server error when no free candidate is found. So within this crate the rule "a server-minted value that keys a store map is re-rolled against that map" is applied at two of three mint sites and skipped at the third, even though that third index carries a documented one-to-one invariant.

If two creates ever draw one activation key, the second `insert` silently drops the first connection's index entry. `DescribeConnectionProposal` and `AcceptConnectionProposal` both resolve a key through that one index (`proposal_in`), so the key would then describe — and let a caller ACCEPT, selecting the attach point for — the newer connection, while the earlier connection's proposal becomes permanently unreachable (its key names nothing, and no other handle reaches a proposal). The record store and the index would be out of step in the one direction `drop_dangling_index_entries` cannot repair: it drops entries naming no connection, never restores an entry a write overwrote.

## Evidence

The check this mint skips, applied one line above it to the OTHER store key — services/service-com-amazonaws-interconnect-interconnect/src/ops/create_connection.rs:510-525:
```
        // Server-owned identity. The prefix comes from the environment's provider
        // kind and the suffix is random, so a candidate that is already taken is
        // re-rolled — a bounded number of times, so the loop cannot spin.
        let prefix = crate::state::connection_id_prefix(&environment.provider);
        let id = (0..crate::state::ID_ALLOCATION_ATTEMPTS)
            .map(|_| crate::state::new_connection_id(prefix))
            .find(|candidate| !store.connections.contains_key(candidate));
        let Some(id) = id else {
            return Err(CreateConnectionErrorModeled::InterconnectServerException(
                InterconnectServerException {
                    message: "could not allocate a free connection identifier".to_string(),
                },
            )
            .into());
        };
        let activation_key = crate::state::new_activation_key();
```
and the unguarded insert into the index — create_connection.rs:605-607:
```
        store
            .activation_keys
            .insert(activation_key, id.clone());
```

The sibling handler that DOES apply the rule to a full-UUID identifier — services/service-com-amazonaws-interconnect-interconnect/src/ops/start_partner_availability_search.rs:239-254:
```
        // Server-owned identity, drawn from the system's randomness in the form
        // `SearchIdentifier` states; a candidate that is already taken is re-rolled a
        // bounded number of times, so the loop cannot spin.
        let id = (0..crate::state::ID_ALLOCATION_ATTEMPTS)
            .map(|_| crate::state::partner_availability::new_search_id())
            .find(|candidate| !store.searches.contains_key(candidate));
        let Some(id) = id else {
            return Err(
                StartPartnerAvailabilitySearchErrorModeled::InterconnectServerException(
                    InterconnectServerException {
                        message: "could not allocate a free search identifier".to_string(),
                    },
                )
                .into(),
            );
        };
```
and that identifier is the SAME mint the activation key is derived from — services/service-com-amazonaws-interconnect-interconnect/src/state/partner_availability.rs:235-237 `pub fn new_search_id() -> String { super::new_shared_id() }`, beside services/service-com-amazonaws-interconnect-interconnect/src/state.rs:1354-1359 `pub fn new_activation_key() -> String { uuid::Uuid::new_v4().simple().to_string().to_ascii_uppercase() }`.

The invariant the overwrite breaks, stated by the store itself — services/service-com-amazonaws-interconnect-interconnect/src/state.rs:367-373:
```
    /// `activationKey` -> connection id: the reverse index
    /// `DescribeConnectionProposal` / `AcceptConnectionProposal` resolve a
    /// partner-portal key through. One entry per stored connection, dropped with it,
    /// so it is bounded by [`MAX_STORED_RECORDS`] too.
    pub activation_keys: BTreeMap<String, String>,
```
and the only repair pass, which cannot restore an overwritten entry — state.rs:480-486 `drop_dangling_index_entries` only `retain`s entries whose connection is still stored.

Test coverage: `tests/all/connection_proposal.rs` and `tests/all/connection_lifecycle.rs` drive one key per connection; no test in the crate asserts that two creates never share an `activationKey`, and the unit tests in `state.rs` assert nothing about `activation_keys` uniqueness — while the search mint's freeness loop is the pattern `start_partner_availability_search.rs` states for itself.

## Steps to Reproduce

1. Read services/service-com-amazonaws-interconnect-interconnect/src/ops/create_connection.rs:513-516: the connection id is re-rolled until `!store.connections.contains_key(candidate)`, and an exhausted loop answers InterconnectServerException.
2. Read line 525 of the same file: `let activation_key = crate::state::new_activation_key();` — drawn once, never compared against `store.activation_keys`.
3. Read lines 605-607: `store.activation_keys.insert(activation_key, id.clone());` — `BTreeMap::insert` replaces any entry already held for that key.
4. Read services/service-com-amazonaws-interconnect-interconnect/src/ops/start_partner_availability_search.rs:242-254: the sibling handler applies the freeness loop to `new_search_id()`, which is `new_shared_id()` — the same UUID mint family the activation key comes from — so the rule is applied there and skipped here.
5. Read services/service-com-amazonaws-interconnect-interconnect/src/state.rs:367-373: `activation_keys` is documented as "One entry per stored connection, dropped with it"; an overwriting insert leaves two stored connections sharing one entry, which `drop_dangling_index_entries` (state.rs:480-486) does not detect or repair.
6. Consequence to check against state.rs:512-517 (`proposal_in`): with the earlier entry overwritten, DescribeConnectionProposal and AcceptConnectionProposal on that key resolve the NEWER connection, and the earlier connection's proposal is reachable through no handle at all.
