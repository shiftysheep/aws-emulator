Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.agentdiscovery#BelfryGlobalDP
Issue-Commit: 123e86687669bad9946b7b2f41cf597e1a2a0564

# The `provenance` filter compares relation values exactly, so the documented `authoritative`/`discovered`/`federated` forms and any other casing match nothing

_Filed: 2026-12-23T05:19:25Z_
_Operation: SearchPublicRecords | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `123e86687669bad9946b7b2f41cf597e1a2a0564`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`SearchPublicRecords` evaluates every filter condition with an EXACT, case-sensitive string comparison between the caller's operand and the strings the record holds (`value == wanted` / `!values.iter().any(|value| value == unwanted)` / `wanted.contains(&value)`). For the `provenance` field the strings a record holds are the raw `ProvenanceLink$relation` values the index stored — `publishedFrom`, `discoveredFrom`, `federatedFrom` — so:

* `{"provenance": {"$eq": "PublishedFrom"}}` (or any other casing of a canonical relation) matches NO record, although the model states the filter takes those values "in any case";
* `{"provenance": {"$eq": "discovered"}}`, `"authoritative"` and `"federated"` — the alternative operand spellings the model says this very filter takes — match NO record;
* the mirror image is worse: `{"provenance": {"$ne": "discovered"}}` admits the WHOLE index, including every record the registry discovered at a partner source, because no held value equals the operand. A caller using a documented operand gets a silently wrong result set with a 200, not a refusal.

Nothing in the crate folds case or maps the alternative spellings: `grep -i 'authoritative|federated|discovered|to_lowercase|eq_ignore_ascii_case'` over the crate finds only prose and the three canonical relation constants, and `PROVENANCE_RELATION_VALUES` holds only the canonical three. No comment or test states a reason for comparing exactly.

The same exact-comparison rule hits the `domain` field for a second, corroborating symptom: `DomainName` is documented "case-insensitive", yet `{"domain": {"$eq": "Payments.Agents.Example.com"}}` matches none of the index's `payments.agents.example.com` record, and `$ne` on that same spelling admits it.

## Evidence

Model, smithy_query(query="doc", shape="ProvenanceRelation") — the sentence states the filter's own behaviour:
"A provenance link's `relation`, in AI Catalog's verb-phrase style ... The `provenance` filter on SearchPublicRecords and ARD takes these values or `authoritative`, `discovered` and `federated`, in any case."

And smithy_query(query="doc", shape="PublicRecord", member="trustManifests"): "`relation` is `publishedFrom` for a record its owner published and `discoveredFrom` for one the registry discovered at a partner source ... The `provenance` filter takes the same values (see `ProvenanceRelation`)."

The handler's comparison — services/service-com-amazonaws-agentdiscovery-belfryglobaldp/src/ops/search_public_records.rs:521-534:
```
holds &= match operator.as_str() {
    OPERATOR_EQ => {
        let wanted = text_operand(field, operand)?;
        carries(held.as_deref(), |value| value == wanted)
    }
    OPERATOR_NE => {
        let unwanted = text_operand(field, operand)?;
        held.as_deref()
            .is_some_and(|values| !values.iter().any(|value| value == unwanted))
    }
    OPERATOR_IN => {
        let wanted = in_operands(field, operand)?;
        carries(held.as_deref(), |value| wanted.contains(&value))
    }
```
The values it compares against, search_public_records.rs:635-641:
```
FIELD_PROVENANCE => record
    .trust_manifests
    .iter()
    .flatten()
    .flat_map(|manifest| manifest.provenance.iter().flatten())
    .flat_map(|link| [link.relation.clone(), link.source_id.clone()])
    .collect(),
```
which are the canonical relations only — src/state/public_index.rs:61-67:
```
/// `ProvenanceRelation$PUBLISHED_FROM` ... One of the model's own `PROVENANCE_RELATION_VALUES`.
const RELATION_PUBLISHED_FROM: &str = "publishedFrom";
...
const RELATION_DISCOVERED_FROM: &str = "discoveredFrom";
```
and src/ops/types/shared_types.rs:19:
```
pub const PROVENANCE_RELATION_VALUES: &[&str] = &["discoveredFrom", "federatedFrom", "publishedFrom"];
```

For the `domain` symptom — smithy_query(query="doc", shape="DomainName"): "FQDN per RFC-1035/1123, case-insensitive, at least two labels." — against the same `value == wanted` arm and src/ops/search_public_records.rs:626 `FIELD_DOMAIN => record.domain.clone().into_iter().collect(),`.

Test coverage: the only provenance-relation row in the grammar table is tests/all/public_record_search.rs:643-647:
```
(
    "$eq on provenance by relation",
    json!({ "provenance": { "$eq": "federatedFrom" } }),
    vec!["support.acme.example".to_string()],
),
```
exact canonical casing only — no row exercises another casing or the `authoritative`/`discovered`/`federated` forms, so nothing pins the current behaviour as intentional. tests/all/filter_bound_refusal_wording.rs only pins operand BOUND refusals, never which records a provenance value selects.

## Steps to Reproduce

1. Boot the emulator from this checkout (the index stands itself up: src/service.rs:70-73 calls `stand_up_index()`), and POST /records/search with {"filters": {"provenance": {"$eq": "discoveredFrom"}}, "maxResults": 100}. Observe the records whose origin is `Origin::Discovered` (e.g. crawler.example.com, gateway.example.com) come back.
2. Repeat with {"filters": {"provenance": {"$eq": "DiscoveredFrom"}}, "maxResults": 100}: 200 with an EMPTY records list, although smithy_query(query="doc", shape="ProvenanceRelation") says the filter takes these values "in any case".
3. Repeat with {"filters": {"provenance": {"$eq": "discovered"}}} and with "authoritative" and "federated": 200, empty records each time, although the same sentence says the filter takes exactly those three alternative values.
4. Repeat with {"filters": {"provenance": {"$ne": "discovered"}}, "maxResults": 100}: the WHOLE index comes back, discovered records included — the documented operand silently narrows nothing.
5. Secondary: POST {"filters": {"domain": {"$eq": "Payments.Agents.Example.com"}}, "maxResults": 100}: empty, while the lowercase spelling returns the record and smithy_query(query="doc", shape="DomainName") calls the FQDN "case-insensitive".
6. Confirm no normalisation exists: grep -rniE 'authoritative|federated|discovered|to_lowercase|eq_ignore_ascii_case' services/service-com-amazonaws-agentdiscovery-belfryglobaldp/src — only prose and the canonical relation constants.
