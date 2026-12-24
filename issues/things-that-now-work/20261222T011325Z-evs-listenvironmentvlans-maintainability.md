Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.evs#AmazonElasticVMwareService
Issue-Commit: 9533670d49fb0bde352362e488b52980d1f393ed

# The "mint a nextToken only when a record is left over" step is open-coded once per paginated handler, five times over

_Filed: 2026-12-22T01:13:25Z_
_Operation: ListEnvironmentVlans | Class: maintainability_

> _Note: this issue was identified against the code base at commit `9533670d49fb0bde352362e488b52980d1f393ed`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate has already single-homed both OPENING halves of its pagination rule: the page bound is `crate::state::page_size` ("The rule lives beside the range it is stated over, so no two paginated operations of this service can bound their pages differently", state.rs:4083-4086) and the cursor resolution is `crate::state::page_cursor` ("It lives beside the two halves it joins, so no two paginated operations of this service can disagree about which tokens resume a listing", state.rs:4285-4288). Both were single-homed by fixed issues 20261028T150331Z-evs-listenvironments-maintainability and 20261119T062902Z-evs-listenvironmentconnectors-maintainability.

The CLOSING half of the same rule is still written out five times, once per `@paginated` handler: take `page_size` items off the scan, then ask the scan for ONE more item and mint a `nextToken` from it only if there is one (and mint none if there is not). The five copies carry the same comment sentence, differing only in the noun ("environment"/"connector"/"host"/"VLAN"/"entitlement"), which is exactly the shape the two already-folded halves had before they were folded.

The copies have already drifted in how they reach the leftover item: three range over a `BTreeMap` and project `(key, _)`, `ListEnvironmentHosts` reads the cursor off the VALUE (`&host.host_name`) rather than off the map key it ranged by, and `ListEnvironmentVlans` stringifies an `i32` (`&vlan.vlan_id.to_string()`) because its listing is a `Vec` keyed by an integer. Five independent spellings of "the next page starts at the first item this one did not report" are five places a future change to token minting (a cursor that must be the collection's key, an extra payload field, or a decision not to mint a token for an exhausted scan) has to be made consistently, and the crate's own stated reason for folding the sibling halves applies unchanged.

Attributed to ListEnvironmentVlans because its copy is the one that already departs furthest from the others (an integer cursor rendered to text, and a linear `filter` instead of a `range`), so it is where the copies are most likely to drift apart. Folding the step into one helper beside `page_size`/`page_cursor` — taking the scan iterator and a key-extractor, exactly as `page_cursor` takes the cursor's own type `T` — changes no response byte and no test.

## Evidence

THE RULE IS ALREADY SINGLE-HOMED ON BOTH OTHER HALVES — services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/state.rs:4083-4086:
```
/// The rule lives beside the range it is stated over, so no two paginated operations of
/// this service can bound their pages differently.
pub fn page_size(max_results: Option<i32>) -> usize {
    max_results.unwrap_or(MAX_PAGE_SIZE).clamp(1, MAX_PAGE_SIZE) as usize
```
and src/state.rs:4285-4288 (`page_cursor`): "It lives beside the two halves it joins, so no two paginated operations of this service can disagree about which tokens resume a listing or about how a token that does not is refused".

COPY 1 — src/ops/list_environments.rs:220-228:
```
        let environment_summaries: Vec<EnvironmentSummary> = matching
            .by_ref()
            .take(page_size)
            .map(|(_, environment)| environment.to_summary())
            .collect();
        // The next page starts at the first environment this one did not report.
        let next_token = matching
            .next()
            .map(|(id, _)| crate::state::encode_page_token(&page_token_key, &scope, id));
```

COPY 2 — src/ops/list_environment_connectors.rs:232-240:
```
        let connectors: Vec<Connector> = remaining
            .by_ref()
            .take(page_size)
            .map(|(_, connector)| connector.to_wire(&input.environment_id))
            .collect();
        // The next page starts at the first connector this one did not report.
        let next_token = remaining
            .next()
            .map(|(key, _)| crate::state::encode_page_token(&page_token_key, &scope, key));
```

COPY 3 — src/ops/list_environment_hosts.rs:228-236 (cursor read off the VALUE, not the map key it ranged by):
```
        let environment_hosts: Vec<Host> = matching
            .by_ref()
            .take(page_size)
            .map(crate::state::StoredHost::to_wire)
            .collect();
        // The next page starts at the first host this one did not report.
        let next_token = matching
            .next()
            .map(|host| crate::state::encode_page_token(&page_token_key, &scope, &host.host_name));
```

COPY 4 — src/ops/list_environment_vlans.rs:221-235 (an i32 cursor rendered to text):
```
        let environment_vlans: Vec<Vlan> = matching
            .by_ref()
            .take(page_size)
            .map(crate::state::StoredVlan::to_wire)
            .collect();
        // The next page starts at the first VLAN this one did not report.
        let next_token = matching
            .next()
            .map(|vlan| {
                crate::state::encode_page_token(
                    &page_token_key,
                    &scope,
                    &vlan.vlan_id.to_string(),
                )
            });
```

COPY 5 — src/ops/list_vm_entitlements.rs:289-297:
```
        let entitlements: Vec<VmEntitlement> = matching
            .by_ref()
            .take(page_size)
            .map(|(_, entitlement)| entitlement.to_wire(&input.environment_id))
            .collect();
        // The next page starts at the first entitlement this one did not report.
        let next_token = matching
            .next()
            .map(|(key, _)| crate::state::encode_page_token(&page_token_key, &scope, key));
```

TEST COVERAGE THAT PINS THE BEHAVIOUR THE FOLD MUST NOT CHANGE — tests/all/page_size_bound.rs:3-22: "The ONE page bound every `@paginated` operation of this service reports a page by, driven end to end over awsJson1_0 through all five of them... The collections differ in size too (three environments, three hosts, three connectors, three entitlements, ten VLAN subnets), so a page of the same size is checked against several collection lengths." and tests/all/page_token_binding.rs:21-34, which walks "every ordered pair of eleven listings — all five paginated operations" and asserts a token this service issued "resumes it exactly where the previous page stopped". Both exercise every one of the five copies through the wire, so a fold that preserves the page and the token leaves them passing unchanged.

## Steps to Reproduce

1. Open src/state.rs and read `page_size` (line 4085) and `page_cursor` (line 4294): both carry the crate's stated reason for single-homing a pagination rule, and both were folded out of the five handlers by earlier fixed issues.
2. grep -n 'The next page starts at' services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/ops — five hits, one per paginated handler (list_environments.rs:225, list_environment_connectors.rs:237, list_environment_hosts.rs:233, list_environment_vlans.rs:226, list_vm_entitlements.rs:294).
3. Read the three lines above and below each hit: the same `take(page_size) … collect()` / `next().map(encode_page_token(...))` step, five times, with five different ways of producing the cursor from the leftover item.
4. Note that two of the five already diverge: list_environment_hosts.rs reads the cursor off the host VALUE rather than off the map key it ranged by, and list_environment_vlans.rs renders an `i32` cursor to text — so a future change to what a cursor must be has to be made five times to stay consistent.
5. Confirm the fold is behaviour-preserving: tests/all/page_size_bound.rs and tests/all/page_token_binding.rs drive all five listings end to end over awsJson1_0 and must pass byte-identically afterwards.
