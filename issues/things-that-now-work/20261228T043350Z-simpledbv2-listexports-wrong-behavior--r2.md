Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.simpledbv2#SimpleDBv2
Issue-Commit: 4703fe5aac407ed10e155f892eae9526870e7b13

# The query-API refusal suite claims "one row per way a request can be wrong" while five published refusal codes have no row anywhere in the crate

_Filed: 2026-12-28T04:33:50Z_
_Operation: ListExports | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `4703fe5aac407ed10e155f892eae9526870e7b13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Filed under `ListExports` because the gap is on this crate's SECOND surface — the Amazon SimpleDB 2009-04-15 query API the same `sdb` service serves beside the modelled `/v2/*` operations (`src/service.rs:198-203` routes it through `override_operation`) — whose actions are not modelled operations, so no operation of this service names it exactly; the crate's earlier query-API findings are likewise filed against the three modelled operations.

`tests/all/simpledb_query_api.rs` carries the suite that is this crate's statement of record for the refusals of that wire, and its own header claims the table under it is exhaustive: "Every refusal of this API answers the status, the code and the sentence the API publishes for it — one row per way a request can be wrong" (simpledb_query_api.rs:958-959). The table that follows (rows at simpledb_query_api.rs:974-1188) has 19 rows and covers `InvalidAction`, `NotImplemented`, `NoSuchVersion`, `MissingParameter`, `InvalidParameterValue`, `NoSuchDomain` and `InvalidNextToken`.

Five refusals this surface publishes, each with its own code, status and sentence in `src/service/sdb_query_api/envelope.rs`, have no row here and no occurrence anywhere else in `tests/`:

* `NumberDomainsExceeded` (409) — raised by `create_domain` (`src/service/sdb_query_api/domains.rs:43-45`) once the registry holds `MAX_DOMAINS`;
* `NumberSubmittedAttributesExceeded` (409) — raised by `submitted_writes` (`src/service/sdb_query_api/items.rs:192-194`) and by `submitted_targets` (items.rs:215-217);
* `TooManyRequestedAttributes` (400) — raised by `requested_names` (items.rs:171-173);
* `NumberItemAttributesExceeded` (409) — raised through `WriteRefusal::ItemAttributesExceeded` (`src/state/simpledb_domains.rs:352-353`, worded by `write_refusal`, sdb_query_api.rs:387-394);
* `NumberDomainBytesExceeded` (409) — raised through `WriteRefusal::DomainBytesExceeded` (simpledb_domains.rs:361-362).

All five are reachable from an ordinary request (251 `CreateDomain` calls; a `PutAttributes`/`DeleteAttributes` carrying 257 `Attribute.N` groups; a `GetAttributes` carrying 257 `AttributeName.N`; a write that leaves an item past 256 pairs or a domain past its byte ceiling), and each answers a status this crate alone decides (409 and 404 arms of `envelope`, neither of which the 19-row table ever exercises). The census sentence therefore states a coverage the file does not have: a maintainer reading it concludes every refusal path of this wire is pinned, when five of them — including three of the four `CONFLICT_STATUS` (409) arms of `envelope.rs` — are pinned by nothing, so their code, status or sentence can change with every test in the crate still passing.

## Evidence

The claim — services/service-com-amazonaws-simpledbv2-simpledbv2/tests/all/simpledb_query_api.rs:958-961:
```
/// Every refusal of this API answers the status, the code and the sentence the API
/// publishes for it — one row per way a request can be wrong.
#[tokio::test]
async fn every_refusal_names_the_published_code_and_sentence() {
```
The table under it (simpledb_query_api.rs:974-1188) contains no row for any of the five codes below; its last row is
```
        RefusalCase {
            case: "a continuation token this store did not issue",
            ...
            code: "InvalidNextToken",
```

The five refusals the surface publishes — src/service/sdb_query_api/envelope.rs:242-287:
```
/// The refusal for a `CreateDomain` past the account's domain quota.
pub fn number_domains_exceeded() -> QueryApiError {
    QueryApiError { status: CONFLICT_STATUS, code: "NumberDomainsExceeded",
        message: "Number of domains limit exceeded.".to_string() }
}
...
        code: "NumberItemAttributesExceeded",
...
        code: "NumberSubmittedAttributesExceeded",
...
        code: "NumberDomainBytesExceeded",
...
/// The refusal for a `GetAttributes` asking for more attribute names than the API admits.
pub fn too_many_requested_attributes() -> QueryApiError {
    QueryApiError { status: CLIENT_ERROR_STATUS, code: "TooManyRequestedAttributes",
        message: "Too many attributes requested.".to_string() }
}
```

Each is reachable from a request:
- src/service/sdb_query_api/domains.rs:43-45: `if !store.lock().create_domain(domain_name) { return Err(envelope::number_domains_exceeded()); }`
- src/service/sdb_query_api/items.rs:192-194: `if groups.len() > MAX_SUBMITTED_ATTRIBUTES { return Err(envelope::number_submitted_attributes_exceeded()); }`
- src/service/sdb_query_api/items.rs:171-173: `if requested.len() > MAX_SUBMITTED_ATTRIBUTES { return Err(envelope::too_many_requested_attributes()); }`
- src/state/simpledb_domains.rs:352-353: `if pairs > MAX_ITEM_ATTRIBUTES { return Err(WriteRefusal::ItemAttributesExceeded); }`
- src/state/simpledb_domains.rs:361-362: `if without_item.saturating_add(item_bytes(item_name, &item)) > MAX_DOMAIN_BYTES { return Err(WriteRefusal::DomainBytesExceeded); }`

Test coverage: a search of `services/service-com-amazonaws-simpledbv2-simpledbv2/tests` for `NumberDomainsExceeded|NumberItemAttributesExceeded|NumberSubmittedAttributesExceeded|NumberDomainBytesExceeded|TooManyRequestedAttributes` returns no match at all, while the sibling refusal classes of the same wire do have suites (`tests/all/one_expected_condition_per_write.rs` for the conditional-write codes, `tests/all/sdb_action_less_request.rs` for `MissingAction`, `tests/all/sdb_empty_credential_fields.rs` for `IncompleteSignature`).

## Steps to Reproduce

1. Read services/service-com-amazonaws-simpledbv2-simpledbv2/tests/all/simpledb_query_api.rs:958-959 — the suite states it carries "one row per way a request can be wrong" for every refusal of the 2009-04-15 API.
2. Read the table it introduces (simpledb_query_api.rs:974-1188) and list the codes it asserts: InvalidAction, NotImplemented, NoSuchVersion, MissingParameter, InvalidParameterValue, NoSuchDomain, InvalidNextToken.
3. Read src/service/sdb_query_api/envelope.rs:242-287 and note five further published refusals: NumberDomainsExceeded, NumberItemAttributesExceeded, NumberSubmittedAttributesExceeded, NumberDomainBytesExceeded, TooManyRequestedAttributes.
4. Confirm each is reachable from a request: domains.rs:43-45, items.rs:171-173, items.rs:192-194, items.rs:215-217, simpledb_domains.rs:352-353 and :361-362.
5. Search the whole tests/ tree for those five code strings: there is no occurrence, so no test anywhere asserts their status, code or sentence — the census sentence overstates what the suite spans.
