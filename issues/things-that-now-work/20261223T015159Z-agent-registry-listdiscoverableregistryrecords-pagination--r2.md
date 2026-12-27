Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.agentregistry#AgentRegistry
Issue-Commit: 1b2dd2d76a4103adc67af9484d53c70f18fff676

# A list nextToken resumes a walk under filters the page it names was never cut with, though the sibling search read refuses exactly that replay

_Filed: 2026-12-23T01:51:59Z_
_Operation: ListDiscoverableRegistryRecords | Class: pagination_

> _Note: this issue was identified against the code base at commit `1b2dd2d76a4103adc67af9484d53c70f18fff676`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListDiscoverableRegistryRecords` mints its `nextToken` over the registry id and the last record id ALONE. The `filters` the page was cut with are no part of the position, and nothing on the resume path compares them: a token issued for a walk filtered to `recordType=MCP` is accepted, with HTTP 200, by a request that carries no `filters` at all or a different `filters` list, and the next page is then cut from that OTHER record set at the key established in the first one.

The records of the new filter set that sort BELOW the resume key are served by no page of that walk — they sort before the position the token names and the filter change is never noticed — so the walk silently loses them, which is exactly what the handler's own comments promise cannot happen ("so no record is repeated or skipped", twice).

The crate already draws the line this read is on the wrong side of, in its OTHER paginated read. `SearchDiscoverableRegistryRecords` fingerprints the members that SELECT the result set — the query, the registries, the metadata `filters` and the ranking method — into the token and answers `400 ValidationException` for a replay that changes any of them, while deliberately leaving `maxResults` out because it only SIZES the page. The list read binds the registry (for a reason its own constant spells out: "the registry a token was issued for is part of the position it names, so a walk is resumed only by a request naming that registry") but not the `filters`, although a `filters` list narrows the very record set the position indexes into, just as the registry does.

The fix is to make the list token name the walk it was issued for, the same way the sibling read's does, so a request that changes the `filters` mid-walk is refused instead of silently resumed. `maxResults` must stay free, as it already is in both reads.

## Evidence

THE LIST TOKEN CARRIES NO FILTER — services/service-com-amazonaws-agentregistry-agentregistry/src/ops/list_discoverable_registry_records.rs:340-346:
```
fn encode_next_token(
    key: &crate::state::page_tokens::PageTokenKey,
    registry_id: &str,
    last_record_id: &str,
) -> String {
    crate::state::page_tokens::mint(key, &format!("{TOKEN_PREFIX}{registry_id}:{last_record_id}"))
}
```
and the resume path compares the registry and nothing else — same file, :366-383:
```
fn decode_next_token(
    key: &crate::state::page_tokens::PageTokenKey,
    token: &str,
    registry_id: &str,
) -> Result<String, TokenRefusal> {
    let decoded = crate::state::page_tokens::payload(key, token).ok_or(TokenRefusal::NotIssued)?;
    let (named_registry, record_id) = decoded
        .strip_prefix(TOKEN_PREFIX)
        .and_then(|position| position.split_once(':'))
        .ok_or(TokenRefusal::NotIssued)?;
    if !is_registry_id(named_registry) || record_id.contains(':') {
        return Err(TokenRefusal::NotIssued);
    }
    if named_registry != registry_id {
        return Err(TokenRefusal::OtherRegistry);
    }
    Ok(record_id.to_string())
}
```
The filters are applied to the page but never to the token — same file, :269-287:
```
        let page = crate::state::record_page::page_after(
            registry
                .discoverable_records()
                .filter(|record| matches_filters(record, &narrowed)),
            start_after.as_deref(),
            max_results,
        );
        ...
        let next_token = page
            .resume_after
            .map(|last| encode_next_token(&token_key, &registry.registry_id, last));
```

THE PROMISE THE CODE BREAKS — same file, :214-215:
```
        // Resume exactly after the record the previous page stopped on, so no record
        // is repeated or skipped.
```
and :282-285:
```
        // A token only while matching records are left unserved: `nextToken` "is absent
        // when there are no more results". It names the record this page stopped on, so the
        // next page resumes strictly after it and no record is repeated or skipped.
```

THE STATED REASON FOR BINDING THE REGISTRY, WHICH APPLIES VERBATIM TO THE FILTERS — same file, :410-413:
```
/// The rule a request replaying a token this read issued for another registry broke: the
/// registry a token was issued for is part of the position it names, so a walk is resumed
/// only by a request naming that registry.
const REGISTRY_MUST_MATCH: &str = "the request must name the registryId of the request this \
                                   pagination token was returned for.";
```

THE SIBLING READ IN THE SAME CRATE DOES BIND ITS SELECTING MEMBERS — services/service-com-amazonaws-agentregistry-agentregistry/src/ops/search_discoverable_registry_records.rs:231-243:
```
        let fingerprint = SearchFingerprint::of(
            &input.search_query,
            &input.registry_ids,
            filter_expression(input.filters.as_ref()),
            search_type.as_str(),
        );
        let token_key = crate::state::page_tokens::token_key::<_, Self::Error>(&*self.engine)?;
        let page = match input.next_token.as_deref() {
            None => search_page::first_page(),
            Some(token) => {
                search_page::resume(&token_key, token, &fingerprint).map_err(refused_token)?
            }
        };
```
and services/service-com-amazonaws-agentregistry-agentregistry/src/state/search_page.rs:48-51, which states the SELECTING-vs-SIZING distinction the list read does not keep:
```
    /// The fingerprint of one search: its query, the registries it searches, its metadata
    /// filter and the ranking method it asked for — the four members `nextToken` names, and
    /// nothing else, so `maxResults` may differ from page to page as any paginated read
    /// allows.
```
with the refusal class — search_page.rs:111-113:
```
    /// The token was issued, for a search asking something else: the resuming request
    /// does not repeat the query, the registries, the filter or the ranking method.
    OtherSearch,
```

TEST COVERAGE. The sibling check is pinned, including the filter row and the page-size contrast — tests/all/discovery_read_path.rs:2840-2860:
```
        (
            "the same search at another page size, which the token does not name",
            with("maxResults", json!(3)),
            true,
        ),
        ...
        (
            "a metadata filter the first page did not carry",
            with("filters", json!({ "recordType": { "$eq": "CUSTOM" } })),
            false,
        ),
```
No test of this crate replays a LIST token with changed filters: every filtered list walk resends the same `filters` on every page — tests/all/discovery_read_path.rs:516-526 (`list_every_page`):
```
        if let Some(filters) = filters.clone() {
            body["filters"] = filters;
        }
        if let Some(token) = &next_token {
            body["nextToken"] = json!(token);
        }
```
used by `list_applies_filters_conjunctively` (same file, :780-787), so binding the list token to its `filters` leaves every existing test passing.

## Steps to Reproduce

1. Seed the registry the suite's `seeded_router()` builds (registry `abc123def456`, discoverable records rec000000001 of recordType MCP, rec000000002 of AGENT, rec000000004 of SKILL).
2. POST /registries/abc123def456/discoverable-records-list with {"maxResults":1,"filters":[{"name":"recordType","values":["MCP"]}]} — 200 with rec000000001 and a nextToken naming that record.
3. Replay that token with a DIFFERENT filter set: POST the same path with {"maxResults":1,"filters":[{"name":"recordType","values":["AGENT"]}],"nextToken":"<token>"} — observe HTTP 200. The page is cut from the AGENT record set at a key established in the MCP walk, so any AGENT record whose recordId sorts BELOW rec000000001 is served by no page of this walk.
4. Replay the same token with no `filters` member at all — observe HTTP 200 and an UNFILTERED page resuming after rec000000001, although the token was issued for a filtered walk.
5. Contrast with the sibling read: POST /discoverable-records-search for the first page of a search carrying `filters`, then replay its nextToken with a different `filters` — observe 400 ValidationException naming nextToken (tests/all/discovery_read_path.rs:2826 pins this), while the same replay with only `maxResults` changed is served.
