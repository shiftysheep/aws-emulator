Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.agentdiscovery#BelfryGlobalDP
Issue-Commit: 5493284d2ac43e666f378f8c7837f931e7cfc3e4

# Scope the nextToken digest to the canonical query terms, not the raw query text

_Filed: 2026-12-24T09:29:35Z_
_Operation: SearchPublicRecords | Class: pagination_

> _Note: this issue was identified against the code base at commit `5493284d2ac43e666f378f8c7837f931e7cfc3e4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`SearchPublicRecords` binds a `nextToken` to a digest of the "criteria that produced the result set". For the `filters` member the handler deliberately canonicalises before digesting, so that two spellings of the same filter identify the SAME sequence and a walk survives a re-serialised filter. For the free-text query it does not: the digest is taken over the RAW `searchQuery` text, even though the handler itself computes the canonical form of that query (`query_terms`, which case-folds and splits on non-alphanumerics) on the line immediately above and uses ONLY that canonical form to select and rank the records.

Consequence: two requests whose query differs only in case, punctuation, spacing, duplicated terms or term order produce the byte-identical ordered result set (the only thing `relevance` consumes is `terms`, and every use of `terms` is order-insensitive -- `terms.iter().all(..)` and `terms.iter().any(..)`), yet they hash to different sequence identities. A `nextToken` minted by the first is therefore unresolvable under the second, and `resume_offset` answering `None` makes the handler return HTTP 200 with an EMPTY `records` list and no `nextToken` -- a success that silently hides the rest of the result set instead of continuing the walk. A client that normalises or re-cases its own query string between pages (or whose SDK/UI does) loses every record past the first page with no error at all.

The fix is to feed the canonical query the search actually ran -- the `terms` already computed at line 177 -- into `criteria_scope`, the same way the filter document is canonicalised before it is digested. That is the rule the handler's own comment states; the raw text is not "the criteria that produced the result set".

## Evidence

Both sides are in this crate.

(1) The rule the crate states for the token scope -- services/service-com-amazonaws-agentdiscovery-belfryglobaldp/src/ops/search_public_records.rs:712-718:
```
/// The sequence identity a `nextToken` of this search carries: a fixed-width digest of
/// the criteria that produced the result set — the free-text query, the filter
/// expression and the page size.
///
/// The filter arrives as a `document`, whose object members carry no order of their own,
/// so the digest is taken over a canonical rendering ([`append_document`]): two requests
/// naming the same filter identify the same sequence however their JSON was spelled.
```

(2) The code under it, which digests the RAW query instead of the canonical one -- search_public_records.rs:177-183:
```
        let terms = query_terms(input.search_query.as_deref().unwrap_or_default());

        // The sequence a `nextToken` names is the ordered result set ONE set of criteria
        // produces, so the token carries that sequence's identity: a token offered against
        // other criteria names no position in the set being walked, and so names none of
        // its records.
        let criteria = criteria_scope(input.search_query.as_deref(), filters, max_results);
```
and search_public_records.rs:724-725:
```
    let mut scope = String::new();
    append_text(&mut scope, search_query.unwrap_or_default());
```

(3) That the result set depends on `terms` and nothing else about the query's spelling -- search_public_records.rs:685-707 (`fn relevance`) reads only `terms`:
```
fn relevance(record: &PublicRecord, terms: &[String]) -> Option<usize> {
    if terms.is_empty() {
        return Some(0);
    }
...
    if !terms.iter().all(carried) {
        return None;
    }
    searchable.iter().position(|text| {
        text.as_ref()
            .is_some_and(|text| terms.iter().any(|term| text.carries(term.as_str())))
    })
}
```
and the helper it canonicalises with -- services/common/src/document_text_search.rs:55-60:
```
/// The distinct terms a query text names: its alphanumeric runs, case-folded, in the order
/// the query states them with repeats dropped.
///
/// A query is matched term by term rather than as one literal, so the punctuation and
/// spacing the caller typed do not have to be reproduced by the document.
```

(4) The silent-empty-page consequence -- search_public_records.rs:195-210:
```
        let resume_at = match input.next_token.as_deref() {
            Some(token) => resume_offset(token, &key, &criteria),
            None => Some(FIRST_PAGE),
        };
...
        let Some(resume_at) = resume_at else {
            return Ok(SearchPublicRecordsOutput {
                records: Vec::new(),
                next_token: None,
            });
        };
```
with search_public_records.rs:795-797:
```
    if sequence != criteria {
        return None;
    }
```

Test coverage: `tests/all/public_record_search.rs:1026-1106` (`a_token_names_a_page_of_the_search_that_issued_it`) pins the empty-page answer only for genuinely different criteria -- its query row is `json!({ "query": "agent", "maxResults": 2, "nextToken": token.clone() })` against a token minted for `"query": ""` (tests/all/public_record_search.rs:1060-1063), i.e. a query that really does produce a different result set. No test in the crate asserts that a query differing only in case, punctuation or term order is "other criteria", so nothing pins the current behaviour as intentional, and fixing it leaves every existing assertion true.

## Steps to Reproduce

1. Boot the emulator from this checkout and POST /records/search with body {"query": "Payments Orchestrator", "maxResults": 1}. Note the records returned and the nextToken.
2. POST /records/search with body {"query": "payments orchestrator", "maxResults": 1} (no token). Observe the SAME records in the same order -- query_terms case-folds, so the two queries select and rank identically (services/common/src/document_text_search.rs:66-79).
3. POST /records/search with body {"query": "payments orchestrator", "maxResults": 1, "nextToken": "<token from step 1>"}. Observe HTTP 200 with "records": [] and no "nextToken" -- the remainder of an identical result set is silently unreachable.
4. Repeat step 3 with the query punctuated differently ("payments, orchestrator") or with the terms reordered ("orchestrator payments"): same identical result set, same empty page.
5. Compare with the filter component, which does not behave this way: re-spell the filter JSON's key order between two pages and the walk continues, because criteria_scope canonicalises the document via append_document (search_public_records.rs:716-718, :764-775).
