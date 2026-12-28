Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.agentdiscovery#BelfryGlobalDP
Issue-Commit: 077982bf9c848fcf6fec2bee51b304c4ab631621

# Record identity in the index compares a domain identifier byte-for-byte, while the search path folds its case

_Filed: 2026-12-27T17:29:07Z_
_Operation: SearchPublicRecords | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `077982bf9c848fcf6fec2bee51b304c4ab631621`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate applies TWO different comparisons to the same value — the text of a record's `Identifier` when that union member is a domain.

The search path folds ASCII case for it, and says why: `PublicRecord`'s and `Identifier`'s domain member is a `DomainName`, which the model documents as case-insensitive, so `Held::Domain` matches with case folded and `field_values` wraps the identifier's domain member in `Held::Domain`. The crate's own test table drives exactly that: an `$eq` on `identifier` spelled in another case than the index holds selects the record.

The INDEX IDENTITY path does not. `ComAmazonawsAgentdiscoveryBelfryglobaldpState::insert_record` decides whether a published record replaces one already held by comparing `identifier_value(...) == identifier` — plain `String` equality over the raw text. So the same domain identity published in two casings (`Payments.Agents.Example.COM` and `payments.agents.example.com`) is not recognised as the same record: the second publication is APPENDED instead of replacing the first, against that function's own documented rule that "re-publishing one updates the record rather than listing it twice".

The defect is observable through the one operation this service binds: the index then holds two entries for one identity, an unfiltered search reports both (so `records` carries one identity twice and the page/`nextToken` walk counts it twice), and an `identifier` condition — which DOES fold case — matches both entries at once, reporting the superseded record alongside the record that was meant to replace it. The stale copy is never reachable for update again under the new spelling, so the earlier state is effectively orphaned in the index.

## Evidence

The rule the crate cites for the search side — smithy_query(query="doc", shape="DomainName"): "FQDN per RFC-1035/1123, case-insensitive, at least two labels."

The search path folding case for the identifier's domain member — services/service-com-amazonaws-agentdiscovery-belfryglobaldp/src/ops/search_public_records.rs:633-636 and 654-661:
```
    /// A `DomainName` — "FQDN per RFC-1035/1123, case-insensitive, at least two labels" —
    /// so it is matched with ASCII case folded; a domain name's labels are letters,
    /// digits and hyphens, so folding ASCII folds the whole name.
    Domain(String),
...
    fn named_by(&self, operand: &str) -> bool {
        match self {
            Held::Exact(value) => value == operand,
            Held::Domain(value) => value.eq_ignore_ascii_case(operand),
```
and search_public_records.rs:710-715, which is what makes an identifier's domain member one of those folded values:
```
        // The identifier union carries either the domain the record is published under,
        // which is a `DomainName`, or its URI, which carries no such rule.
        FIELD_IDENTIFIER => vec![match &record.identifier {
            Identifier::Domain(domain) => Held::Domain(domain.clone()),
            Identifier::Uri(uri) => Held::Exact(uri.clone()),
        }],
```

The identity path that does not fold it — services/service-com-amazonaws-agentdiscovery-belfryglobaldp/src/state.rs:54-71:
```
    /// Publish `record` into the index, replacing the record its `identifier` already
    /// names and keeping that record's position.
    ///
    /// An identifier is what a public record is known by — the union carries either the
    /// domain it is published under or its URI — so re-publishing one updates the record
    /// rather than listing it twice; a record nothing names yet is appended, which is
    /// what makes the index's order the order it was published in.
    pub fn insert_record(&mut self, record: PublicRecord) {
        let identifier = identifier_value(&record.identifier).to_string();
        match self
            .records
            .iter_mut()
            .find(|held| identifier_value(&held.identifier) == identifier)
        {
            Some(held) => *held = record,
            None => self.records.push(record),
        }
    }
```
(`identifier_value` hands back the raw text, state.rs:87-92: "both are compared, prefixed and reported as the text they are".)

That mixed-case domain identifiers really reach this seam, from the crate's own tests — services/service-com-amazonaws-agentdiscovery-belfryglobaldp/tests/all/filter_value_comparison.rs:62 and :120:
```
            identifier: Identifier::Domain("Payments.Agents.Example.COM".to_string()),
...
            index.insert_record(public_record(entry));
```
and the search side pinning the folded comparison, filter_value_comparison.rs:321-325:
```
        (
            "$eq on a domain identifier in another case",
            json!({ "identifier": { "$eq": "payments.agents.example.com" } }),
            vec![held(0)],
        ),
```
No test publishes one domain identity twice in two casings, so nothing in the crate pins the append-instead-of-replace behaviour as intended; tests/all/stood_up_index.rs:289-336 (`the_standing_index_leaves_an_already_published_store_alone`) only exercises a single casing.

## Steps to Reproduce

1. Build an `engine::InMemoryEngine` and, through `ComAmazonawsAgentdiscoveryBelfryglobaldpState::insert_record`, publish a record with `identifier: Identifier::Domain("Payments.Agents.Example.COM")` and `display_name: "Payments Agent"` (the same shape tests/all/filter_value_comparison.rs:62 seeds).
2. Publish the SAME identity again through `insert_record` with the domain spelled `payments.agents.example.com` and a new `display_name`, i.e. an update to that record.
3. Mount the service on a `MultiServiceRouter` and POST /records/search with `{"maxResults": 100}`: the response `records` carries TWO entries for the one identity instead of the one `insert_record` documents ("re-publishing one updates the record rather than listing it twice"), and the superseded `display_name` is still served.
4. POST /records/search with `{"filters": {"identifier": {"$eq": "payments.agents.example.com"}}, "maxResults": 100}`: because `Held::Domain::named_by` folds case (src/ops/search_public_records.rs:657), BOTH entries match, so one filter on one identity reports two records.
