Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-semantic-index-lifecycle
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-semantic-index-lifecycle
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-09fe0dc7.aliases
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-09fe0dc7.mappings.properties.title.semantic_enrichment.embedding_field
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-09fe0dc7.mappings.properties.title.semantic_enrichment.language_option
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-09fe0dc7.settings
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-09fe0dc7.mappings.properties.summary.semantic_enrichment.embedding_field
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-09fe0dc7.mappings.properties.summary.semantic_enrichment.language_option
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 8fa0ff85eb23160dd8acacf7e39951eabca22475

# opensearch GetIndex serves settings-less and enrichment-less IndexSchema on semantic index reads

> _Note: this issue was identified against the code base at commit `8fa0ff85eb23160dd8acacf7e39951eabca22475`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIndex

## Description
GetIndex answers HTTP 200, but the IndexSchema document it serves carries only the `mappings` tree: the per-index `settings` block and the `aliases` object are absent, and no mapped property configured for automatic semantic enrichment carries a `semantic_enrichment` descriptor. 2 causes, both in service `opensearch`, both on operation GetIndex.

Cause 1 of 2: the first read of an enriched index serves a mappings-only document (fixture opensearch-semantic-index-lifecycle, step task#4).
  AWS: Smithy GetIndex — GET /2021-01-01/opensearch/domain/{DomainName}/index/{IndexName}, success code 200; input DomainName and IndexName are @required @httpLabel (DomainName @length 3..28 @pattern ^[a-z][a-z0-9\-]+$; IndexName @length 1..255 @pattern ^(?!\.\.?$)[^_ ,:"+/*\\|?#><A-Z-][^ ,:"+/*\\|?#><A-Z]*$); output member IndexSchema is a @required `document` shape (errors: ValidationException 400, ResourceNotFoundException 409, AccessDeniedException 403, DisabledOperationException 409, DependencyFailureException 424, ThrottlingException 429, InternalException 500). The model does not describe the document's interior, so for the interior: recorded behavior only. The recording shows the document keyed by the index name, and that index object carrying three sibling members — `aliases`, `mappings` and `settings`. `settings.index` carries the index's own configuration: replication.type, number_of_shards, number_of_replicas, provided_name (the index name taken from the request), the service-chosen uuid, version.created (the engine build number), creation_date (epoch millis) and the `default_pipeline` / `search.default_pipeline` names that automatic semantic enrichment installs for the index. Every mapped property configured for enrichment carries a `semantic_enrichment` object with `embedding_field` (the generated embedding field name, derived from the property name as '<property>_embedding') and `language_option` (the configured language). `aliases` is present as an object and is an empty object when the index has no aliases.
  Emulator: HTTP 200 (the status matches), but the body omits members — $.IndexSchema.<index>.settings is None, $.IndexSchema.<index>.aliases is None, and on the enriched property $.IndexSchema.<index>.mappings.properties.<property>.semantic_enrichment.embedding_field and .language_option are None. Only `mappings` survives.
  Why: a client reading back shard/replica counts, the index uuid, provided_name, or the ingest/search pipeline names that enrichment installed gets null and cannot verify or reproduce the index's configuration; a client confirming that an enrichment was applied to a field — and which embedding field and language it uses — sees no evidence at all, so a correctly enriched index is indistinguishable from an unenriched one; code that iterates `aliases` dereferences null instead of an empty object.
  Fix: the GetIndex response projection (the IndexSchema document serializer) and the index state behind it — the settings block, the aliases map and each property's enrichment descriptor must be persisted and serialized, not only the mappings tree.
  Traces: fixture opensearch-semantic-index-lifecycle step task#4.

Cause 2 of 2: after a second property is enriched the read-back document is still mappings-only, so the configuration change is unobservable (fixture opensearch-semantic-index-lifecycle, step task#7).
  AWS: as Cause 1 (same Smithy signature; interior = recorded behavior only). Once a second mapped property is configured for automatic semantic enrichment, the read-back document carries a `semantic_enrichment` object (embedding_field + language_option) on BOTH enriched properties, alongside the same `settings` and `aliases` members.
  Emulator: HTTP 200 with `settings` and `aliases` still None and `semantic_enrichment` missing on BOTH enriched properties (embedding_field and language_option are None for each).
  Why: the read is the only observable confirmation that an enrichment change took effect, so a client that enriches a second field and reads the index back cannot tell whether the update landed — the response is identical to the pre-update one.
  Fix: same component as Cause 1 — the per-property enrichment descriptor must survive an update and be serialized for every enriched property, not only the most recently configured one.
  Traces: fixture opensearch-semantic-index-lifecycle step task#7.

Neither cause diverges on status or error code: both steps answer 200 as the recording does, so there is no error-message requirement here — the divergence is entirely dropped members in the 200 body. The index name, uuid, creation_date, pipeline names and engine build number in the recording are per-run values that only fill the template; the requirement is that the members are present and derived from the request and the index's own state.

Related already-filed issues: several open issues describe a mappings-only GetIndex IndexSchema for this service (for example 20261214T040124Z-opensearch-getindex-indexschema-returns-mappings-only-without-settings.md, 20261213T225659Z-opensearch-getindex-indexschema-loses-settings-aliases-and-enrichment.md, 20261213T073105Z-opensearch-the-semantic-index-getindex-document-is-served.md and 20261209T151542Z-opensearch-getindex-drops-index-settings-aliases-and-semantic.md). The replay reports owned_by EMPTY for both clusters below — no open issue carries their replay key — so they are filed here as net-new with their own keys.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, bootstrap_signal=false, 134 fixtures replayed, 800 steps (644 passed, 152 mismatched, 4 errored, 0 blocked), score 80.5%, 42 divergence clusters. These two clusters are the only ones with an empty owned_by and an empty stub_path; the other 40 are owned by open issues.

Cause 1 — fixture opensearch-semantic-index-lifecycle step task#4, operation GetIndex, expected status 200, actual status 200; divergence key service=opensearch|GetIndex|status=200->200|keys=$.IndexSchema.<index>.aliases,$.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.embedding_field,$.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.language_option,$.IndexSchema.<index>.settings:
  $.IndexSchema.<index>.settings: missing — expected {'index': {'replication': {'type': 'DOCUMENT'}, 'search': {'default_pipeline': '<index>-search-pipeline'}, 'number_of_shards': '5', 'provided_name': '<index>', 'default_pipeline': '<index>-ingest-pipeline', 'creation_date': '<epoch millis>', 'number_of_replicas': '1', 'uuid': '<service-chosen>', 'version': {'created': '<engine build>'}}} — got None
  $.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.embedding_field: missing — expected the derived embedding field name '<property>_embedding' (i.e. 'title_embedding' for property 'title') — got None
  $.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.language_option: missing — expected the configured language ('ENGLISH') — got None
  $.IndexSchema.<index>.aliases: missing — expected {} (empty object; the index has no aliases) — got None

Cause 2 — fixture opensearch-semantic-index-lifecycle step task#7, operation GetIndex, expected status 200, actual status 200:
  $.IndexSchema.<index>.settings: missing (same expected settings.index block as Cause 1) — got None
  $.IndexSchema.<index>.aliases: missing (expected {}) — got None
  $.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.embedding_field: missing (expected 'title_embedding') — got None
  $.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.language_option: missing (expected 'ENGLISH') — got None
  $.IndexSchema.<index>.mappings.properties.summary.semantic_enrichment.embedding_field: missing (expected 'summary_embedding') — got None
  $.IndexSchema.<index>.mappings.properties.summary.semantic_enrichment.language_option: missing (expected 'ENGLISH') — got None

In the recording the index name resolved to a generated 'items-<token>' value; that and the uuid, creation_date and engine build are per-run values, not requirements. The requirement that diverges is the presence of the `settings`, `aliases` and per-property `semantic_enrichment` members.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from this checkout, then replay wire trace set simparity-wire-aws-v1 (replay_wire_corpus).
2. Replay fixture opensearch-semantic-index-lifecycle: create a domain, create an index with a mapped text property ('title') configured for automatic semantic enrichment, then issue GET /2021-01-01/opensearch/domain/{DomainName}/index/{IndexName} (step task#4).
3. Observe the returned IndexSchema document contains only `mappings`: no `settings` block (no number_of_shards / number_of_replicas / uuid / provided_name / creation_date / version.created, and no default_pipeline or search.default_pipeline), no `aliases` object, and no `semantic_enrichment` object on the enriched property.
4. Configure automatic semantic enrichment on a second property ('summary') and GET the index again (step task#7): `settings` and `aliases` are still absent and neither enriched property carries a `semantic_enrichment` descriptor, so the update is indistinguishable from the previous read.
5. Both steps answer HTTP 200, so the divergence is confined to the dropped members of the 200 body.
