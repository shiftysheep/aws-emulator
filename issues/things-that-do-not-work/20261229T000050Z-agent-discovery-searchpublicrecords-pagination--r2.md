Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.agentdiscovery#BelfryGlobalDP
Issue-Commit: 2dc233c6ac01a3d57e32c63c02f8ad40808f405d

# nextToken sequence identity digests filter operands verbatim, so two spellings of one filter that select the same records cannot resume each other's walk

_Filed: 2026-12-29T00:00:50Z_
_Operation: SearchPublicRecords | Class: pagination_

> _Note: this issue was identified against the code base at commit `2dc233c6ac01a3d57e32c63c02f8ad40808f405d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`criteria_scope` builds the sequence identity a `nextToken` carries, and its own doc comment states the invariant it is supposed to satisfy: every component enters the digest "in the CANONICAL form the search consumed it in, so two requests that produce the same ordered result set identify the same sequence and a walk survives a caller re-spelling its own criteria between pages".

The free-text query component satisfies that invariant (the canonical `terms` are what is digested, src/ops/search_public_records.rs:178, :185, :866-870). The `filters` component does NOT. The document is handed to `append_document_fields`, which emits each string operand VERBATIM (`string\u{1f}{text}`), so the digest is a function of the operand's raw bytes — while the comparison the search actually runs is NOT byte-for-byte: `Held::Domain::named_by` / `begins_with` fold ASCII case for a `DomainName` operand, and `canonical_relation` maps every documented spelling of a `provenance` relation (`authoritative` ↔ `publishedFrom`, in any case) onto one relation.

The result is exactly what the comment says cannot happen: two requests that produce the byte-identical ordered result set are given DIFFERENT sequence identities. A token minted under `{"provenance": {"$eq": "authoritative"}}` and replayed under `{"provenance": {"$eq": "publishedFrom"}}` — or a `domain` operand re-cased between pages — fails `sequence != criteria` in `resume_offset` (search_public_records.rs:919-921), which answers `None`, and the handler then returns HTTP 200 with an EMPTY `records` list and no `nextToken` (search_public_records.rs:207-212). The rest of the result set becomes silently unreachable: a success that hides records rather than continuing the walk.

This is NOT the already-fixed query-text scoping gap (issues/.../20261224T092935Z-agent-discovery-searchpublicrecords-pagination.md): that fix canonicalised the QUERY component (line 185 now passes `&terms`) and left the filter component digesting the caller's raw operands. The fix here is the same shape — the filter operands must enter the digest in the form the comparison consumed them (folded for a `DomainName`-typed field, canonicalised through `canonical_relation` for `provenance`), so the identity is a function of the result set and not of the caller's spelling.

## Evidence

The invariant the handler states for itself — services/service-com-amazonaws-agentdiscovery-belfryglobaldp/src/ops/search_public_records.rs:845-861:
```
/// The sequence identity a `nextToken` of this search carries: a fixed-width digest of
/// the criteria that produced the result set — the free-text query, the filter
/// expression and the page size.
///
/// Each component enters the digest in the CANONICAL form the search consumed it in, so
/// two requests that produce the same ordered result set identify the same sequence and a
/// walk survives a caller re-spelling its own criteria between pages:
...
/// * the filter arrives as a `document`, whose object members carry no order of their own,
///   so the digest is taken over the canonical field sequence of that document
///   ([`append_document_fields`], the one walk this workspace tells two spellings of a
///   document apart by): two requests naming the same filter identify the same sequence
///   however their JSON was spelled.
```

The code under it, which digests the operand text verbatim — search_public_records.rs:872-886:
```
    match filters {
        Some(expression) => {
            let mut fields: Vec<String> = Vec::new();
            append_document_fields(&mut fields, expression);
```
and the walk it calls — services/common/src/document_fingerprint.rs:84-86:
```
            Step::Node(Document::String(text)) => {
                fields.push(format!("string{FIELD_SEPARATOR}{text}"));
            }
```
(member ORDER is canonicalised there; the member VALUES are not.)

The comparison the search actually consumed those operands under — search_public_records.rs:682-700:
```
    fn named_by(&self, operand: &str) -> bool {
        match self {
            Held::Exact(value) => value == operand,
            Held::Domain(value) => value.eq_ignore_ascii_case(operand),
            Held::Relation(value) => canonical_relation(operand)
                .is_some_and(|relation| value.eq_ignore_ascii_case(relation)),
```
and search_public_records.rs:712-727:
```
const PROVENANCE_RELATIONS: &[(&str, &str)] = &[
    ("publishedFrom", "authoritative"),
    ("discoveredFrom", "discovered"),
    ("federatedFrom", "federated"),
];

fn canonical_relation(operand: &str) -> Option<&'static str> {
```

That these spellings really do produce ONE result set, pinned by this crate's own tests — tests/all/filter_value_comparison.rs:363-370:
```
/// Every documented spelling of one relation selects the SAME records, and `$ne` on any
/// of them selects exactly the rest of the index — so a caller using a documented operand
/// never gets a silently wider or narrower result set than one using another.
#[tokio::test]
async fn every_documented_spelling_of_a_relation_selects_the_same_records() {
```
and filter_value_comparison.rs:294-302 for the domain side:
```
        (
            "$eq on a domain spelled in lower case",
            json!({ "domain": { "$eq": "payments.agents.example.com" } }),
            vec![held(0)],
        ),
        (
            "$eq on a domain spelled in upper case",
            json!({ "domain": { "$eq": "PAYMENTS.AGENTS.EXAMPLE.COM" } }),
            vec![held(0)],
        ),
```

The silent-empty-page consequence — search_public_records.rs:197-212 and :916-922:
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
```
fn resume_offset(token: &str, key: &PageTokenKey, criteria: &str) -> Option<usize> {
    let cursor = page_cursor(key, token)?;
    let (sequence, offset) = cursor.split_once(':')?;
    if sequence != criteria {
        return None;
    }
```

Test coverage: tests/all/filter_scope_canonicalisation.rs pins only member-ORDER canonicalisation (`a_token_resumes_the_sequence_its_own_filter_document_produces`, :78-121) and cross-filter rejection between SEMANTICALLY DIFFERENT filters (`a_token_names_no_page_of_another_filters_sequence`, :126-161). No case in that table re-spells one filter's operand case or uses a relation's alternative spelling, so nothing pins the current behaviour as intentional, and correcting it leaves every existing assertion true.

## Steps to Reproduce

1. Boot the emulator from this checkout (the standing index is stood up by EmulatedService::with_engine, src/service.rs:83-90).
2. POST /records/search with body {"filters": {"provenance": {"$eq": "authoritative"}}, "maxResults": 1}. Note the one record returned and the nextToken.
3. POST /records/search with body {"filters": {"provenance": {"$eq": "publishedFrom"}}, "maxResults": 1} (no token). Observe the SAME record: tests/all/filter_value_comparison.rs:369-424 pins that every documented spelling of one relation selects the same records.
4. POST /records/search with body {"filters": {"provenance": {"$eq": "publishedFrom"}}, "maxResults": 1, "nextToken": "<token from step 2>"}. Observe HTTP 200 with "records": [] and no "nextToken" — the remainder of an identical result set is silently unreachable.
5. Repeat with a domain operand re-cased between pages: mint a token under {"filters": {"domain": {"$eq": "tools.example.com"}}, "maxResults": 1} and replay it under {"filters": {"domain": {"$eq": "TOOLS.EXAMPLE.COM"}}, "maxResults": 1, "nextToken": "<token>"}: same identical result set (filter_value_comparison.rs:294-307), same empty page.
6. Compare with the query component, which does satisfy the invariant: re-case the `query` text between pages and the walk continues, because criteria_scope is fed the canonical `terms` (src/ops/search_public_records.rs:178, :185).
