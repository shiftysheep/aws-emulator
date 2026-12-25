Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.agentdiscovery#BelfryGlobalDP
Issue-Commit: 9f3889717bd853ec359cb4ab2b16abf9023cfbb9

# Replace the hand-rolled filter-document canonicalisation with service_common::document_fingerprint

_Filed: 2026-12-23T00:58:26Z_
_Operation: SearchPublicRecords | Class: maintainability_

> _Note: this issue was identified against the code base at commit `9f3889717bd853ec359cb4ab2b16abf9023cfbb9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`SearchPublicRecords` mints its pagination token over a digest of the request's criteria, and to make the caller-supplied `filters` document digest the same way however its JSON object members happened to be ordered it hand-rolls a canonical walk of `aws_smithy_types::Document` (`append_text` + `append_document`, sorting each object's members into a `BTreeMap` before rendering).

`service_common` — already a dependency of this crate, used here for `page_tokens` and `document_text_search` — owns exactly this walk in `document_fingerprint`, which renders an object's members in sorted key order for precisely the same reason (two deserializations of one payload must digest alike) and whose module doc explicitly forbids new copies. The shared walk is additionally iterative over an explicit worklist rather than recursive, so it costs heap instead of stack on a deeply nested document.

The defect is the second copy: the crate now states the "how two spellings of one document are told apart" rule twice, in two renderings (`kind`+`size`-led fields vs. length-prefixed text with `{`/`[`/`,`/`=` punctuation), so the two can drift. The fix is to build the criteria scope's document half from `service_common::document_fingerprint::append_document_fields` and delete `append_document` (and `append_text`'s document uses) from the handler. `nextToken` is opaque and already authenticated under a per-store random `PageTokenKey`, so no test asserts a literal token value and no response member's meaning or modelled length changes.

## Evidence

This crate's own copy — services/service-com-amazonaws-agentdiscovery-belfryglobaldp/src/ops/search_public_records.rs:744-746:
```
/// One document inside a scope, with object members in key order — the canonical
/// rendering two spellings of one filter agree on.
fn append_document(scope: &mut String, document: &Document) {
```
and its object arm, search_public_records.rs:764-766:
```
Document::Object(entries) => {
    let ordered: ::std::collections::BTreeMap<&String, &Document> =
        entries.iter().collect();
```
reached from search_public_records.rs:716-728:
```
/// The filter arrives as a `document`, whose object members carry no order of their own,
/// so the digest is taken over a canonical rendering ([`append_document`]): two requests
/// naming the same filter identify the same sequence however their JSON was spelled.
...
    Some(expression) => append_document(&mut scope, expression),
```

The shared home for that same rule — services/common/src/document_fingerprint.rs:15-29:
```
//! it renders differently and one payload digests two ways. The walk here therefore emits an object's members in SORTED KEY
//! order, ...
//! The walk is iterative, over an explicit worklist, so it costs heap rather than stack
//! however deeply a caller nested the document, ...
//! Three service crates still carry their own copy of this walk
//! (`grep -rln 'fn append_document' services/*/src/`); they are to be migrated onto this
//! one, and nothing new should write another.
```
with the public seam at services/common/src/document_fingerprint.rs:54: `pub fn append_document_fields(fields: &mut Vec<String>, document: &Document) {`.

The crate already depends on it — services/service-com-amazonaws-agentdiscovery-belfryglobaldp/Cargo.toml:27: `service-common = { path = "../common" }`, and `grep -rn 'fn append_document' services` lists this handler as one of the remaining copies.

Test coverage that must stay green and unchanged: tests/all/public_record_search.rs:1026 `a_token_names_a_page_of_the_search_that_issued_it` (replaying a token answers the same page; a token offered against another query, page size or filter answers an empty page with no token), tests/all/stood_up_index.rs:181 `a_full_page_resumes_where_the_previous_page_ended`, and tests/all/stood_up_index.rs:112-116 which pins only the token's modelled `@length{1,2048}`, never its text.

## Steps to Reproduce

1. Open services/service-com-amazonaws-agentdiscovery-belfryglobaldp/src/ops/search_public_records.rs and read `criteria_scope` (line 719) with its helpers `append_text` (738) and `append_document` (746): a full canonical rendering of `aws_smithy_types::Document` with objects sorted by key.
2. Open services/common/src/document_fingerprint.rs and read lines 15-29 and `append_document_fields` (line 54): the same canonical walk, sorted-key objects, declared the ONE such walk with 'nothing new should write another'.
3. Confirm the crate already links it: services/service-com-amazonaws-agentdiscovery-belfryglobaldp/Cargo.toml:27 `service-common = { path = "../common" }`.
4. Run `grep -rn 'fn append_document' services` and observe this handler listed among the un-migrated copies the shared module names.
