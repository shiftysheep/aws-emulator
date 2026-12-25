Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.agentregistry#AgentRegistry
Issue-Commit: 13c6b13b154b7bb758a8888d1c844db07719aa0a

# HYBRID search drops every record the query's terms do not all match, so the default search type contributes no semantic ranking

_Filed: 2026-12-19T00:03:28Z_
_Operation: SearchDiscoverableRegistryRecords | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `13c6b13b154b7bb758a8888d1c844db07719aa0a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`SearchMode::Hybrid` computes its rank with `keyword_rank(&searchable, terms)?`. `keyword_rank` answers `None` unless EVERY whitespace-separated term of the query occurs verbatim (case-folded `str::contains`) somewhere in the record's searchable text, and the `?` makes `SearchMode::rank` answer `None`, which the ranking walk turns into `continue` — the record is not a result at all. So `HYBRID`'s result SET is exactly `KEYWORD`'s; the similarity score only reorders records inside a keyword band it never admits a record into.

The model declares `SearchType$HYBRID` as the combination of the two rankings and names the query shape it is for, and `searchType`'s own doc makes `HYBRID` the method a request that names none is served by in a Region that supports semantic search — which is the Region this emulator reports (`DEFAULT_SEARCH_TYPE: SearchMode = SearchMode::Hybrid`). The consequence is that the DEFAULT ranking of an operation the model documents as searching "using a natural language query" answers with nothing whenever one word of that query does not occur literally in a record's text, while `SEMANTIC` — which shares the same `similarity` function already present in this handler — answers with a ranking over the same store. The crate's own suite records exactly that contrast: for the query "tide forecast harbor", `SEMANTIC` answers 3 records and `HYBRID` (and the omitted default) answer none.

## Evidence

Smithy, `SearchType$HYBRID` (smithy_query doc, shape="SearchType", member="HYBRID"): "Combines keyword ranking and semantic ranking. Use this type when a query mixes specific terms with a natural language description."
Smithy, `SearchDiscoverableRegistryRecords` (smithy_query doc): "Searches the discoverable registry records in a registry using a natural language query. Returns metadata for the matching records ordered by relevance."
Smithy, `SearchDiscoverableRegistryRecordsRequest$searchType` (smithy_query doc): "If you omit this parameter, the service uses HYBRID in Amazon Web Services Regions that support semantic search..."

Handler, services/service-com-amazonaws-agentregistry-agentregistry/src/ops/search_discoverable_registry_records.rs:477-480:
```
            // Both rankings: the keyword match first, the closest to the query within it.
            Self::Hybrid => (
                keyword_rank(&searchable, terms)?,
                similarity(&searchable, search_query),
            ),
```
src/ops/search_discoverable_registry_records.rs:785-797 (membership is decided by the terms alone):
```
fn keyword_rank(searchable: &[Vec<String>; SEARCHABLE_FIELDS], terms: &[String]) -> Option<usize> {
    if terms.is_empty() { return Some(0); }
    ...
    if !terms.iter().all(occurs_anywhere) { return None; }
```
src/ops/search_discoverable_registry_records.rs:299-302 (a `None` rank is not a result):
```
                let Some(ranked_record) = search_type.rank(record, &terms, &input.search_query)
                else {
                    continue;
                };
```
src/ops/search_discoverable_registry_records.rs:385 — `const DEFAULT_SEARCH_TYPE: SearchMode = SearchMode::Hybrid;`

Test coverage of the current behaviour, tests/all/discovery_read_path.rs:2788-2804 (`a_semantic_search_ranks_records_whose_text_no_term_of_the_query_matches`):
```
    // The contrast: the same query under the two methods whose result set the query's
    // terms decide carries no record at all.
    for search_type in [Some(KEYWORD), Some(HYBRID), None] {
        ...
        assert!(
            record_ids(&case, &response).is_empty() && response["nextToken"].is_null(),
```
The test's stated reason is that `HYBRID`'s result set is "decided" by the query's terms — which is the reading the `SearchType$HYBRID` doc quoted above contradicts.

## Steps to Reproduce

1. Seed a registry with an APPROVED discoverable record whose name/description/descriptor text does not contain every word of the query below (the suite's `seeded_router()` records suffice).
2. POST /discoverable-records-search with {"registryIds":["abc123def456"],"searchQuery":"tide forecast harbor","searchType":"SEMANTIC","maxResults":20} — observe 200 with a ranking over every discoverable record.
3. Repeat the same request with "searchType":"HYBRID", and again with `searchType` omitted (so the default HYBRID applies).
4. Observe `registryRecords` is empty in both HYBRID cases: the semantic half of the combined ranking admitted no record, because `SearchMode::Hybrid` dropped every record `keyword_rank` answered `None` for.
