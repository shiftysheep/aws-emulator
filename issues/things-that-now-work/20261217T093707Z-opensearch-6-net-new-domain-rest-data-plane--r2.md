Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: opensearch.document-id-over-512-bytes-rejected opensearch.mapping-total-fields-limit-refuses-the-field-past-the-limit-rejected opensearch.terms-query-over-max-terms-count-rejected opensearch.external-version-not-above-stored-version-rejected opensearch.update-api-painless-script-increments-and-ctx-op-none-is-noop opensearch.update-missing-document-without-upsert-rejected-while-upsert-and-scripted-upsert-create-it opensearch.r8gd-large-bulk-body-of-100-mib-indexed-and-one-byte-more-rejected opensearch.r8gd-medium-bulk-body-of-100-mib-indexed-and-one-byte-more-rejected
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch.document-id-over-512-bytes-rejected|run#16|AssertionError|assert got == (
Issue-Key: opensearch.mapping-total-fields-limit-refuses-the-field-past-the-limit-rejected|run#13|AssertionError|assert got == (400, "illegal_argument_exception",
Issue-Key: opensearch.terms-query-over-max-terms-count-rejected|run#16|AssertionError|assert got == (
Issue-Key: opensearch.external-version-not-above-stored-version-rejected|run#8|AssertionError|assert status == 201 and first.get("_version") == 5, (
Issue-Key: opensearch.update-api-painless-script-increments-and-ctx-op-none-is-noop|run#8|AssertionError|assert status == 200, f"scripted _update answered HTTP {status}, expected 200: {upd!r}"
Issue-Key: opensearch.update-missing-document-without-upsert-rejected-while-upsert-and-scripted-upsert-create-it|run#7|AssertionError|assert status == 404, f"script-only _update of missing {plain!r} answered HTTP {status}, expected 404: {refused!r}"
Issue-Key: opensearch.r8gd-large-bulk-body-of-100-mib-indexed-and-one-byte-more-rejected|_send#16|BrokenPipeError|sock.sendall(body)
Issue-Key: opensearch.r8gd-medium-bulk-body-of-100-mib-indexed-and-one-byte-more-rejected|_send#16|BrokenPipeError|sock.sendall(body)
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 7f4a6d3e3f3a02d93221a305d22ed09b7bf1ba3d

# opensearch: 6 net-new domain REST data-plane causes — the id-length, mapping-field, max_terms_count and 100 MiB body limits are not enforced, external versioning is ignored, and scripted _update is unsupported

> _Note: this issue was identified against the code base at commit `7f4a6d3e3f3a02d93221a305d22ed09b7bf1ba3d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ESHttpPut

## Description
SIX net-new root causes on service `opensearch`, all in the domain's signed REST data plane, each grounded in a failing behavioral check the suite report marked neither ALREADY FILED nor OWNED. This bundle must close SIX causes before submitting; each cause below names its own failing check ids, and `trace_ids` lists all eight checks a fixer must re-replay.

Open issues that do NOT cover any cause here (named only so they are not re-filed): 20261211T033115Z-opensearch-read-path-projections-drop-modeled-and-recorded.md, 20261212T130101Z-opensearch-getindex-serves-a-mappings-only-indexschema-dropping.md, 20261213T222510Z-opensearch-getindex-drops-the-semantic-index-settings-block.md and 20261214T055311Z-opensearch-getindex-serves-settings-less-and-enrichment-less.md (all about what the control-plane GetIndex IndexSchema projection contains, not about what the domain's own HTTP endpoint does with a write or a search), and 20261216T103004Z-opensearch-published-reference-catalogs-diverge-across-instance-types.md (published catalog reads). No fixed issue claims any of these six paths, so nothing here is a reopening.

=== Cause 1 of 6: a document id longer than 512 bytes is accepted and indexed instead of being refused ===
Failing check: opensearch.document-id-over-512-bytes-rejected.
AWS: recorded behavior only (this is the engine's REST data plane, not the Smithy control-plane model). An index request whose _id is 512 bytes is created (HTTP 201) and reads back; one byte more is refused with HTTP 400 and an error object of type `action_request_validation_exception` whose `reason` is `Validation Failed: 1: id [<id>] is too long, must be no longer than 512 bytes but was: <actual byte length>;` — fixed text apart from the id echoed from the request and the two numbers (the 512-byte bound and the submitted id's byte length). The refused document is not stored: _count stays at 1 and a term search for its field value returns no hits.
Emulator: the 513-byte id is accepted — the write answers HTTP 201 with no error object at all (`a 513-byte id answered (201, None) with reason None`).
Why: a client that relies on the engine to bound document ids silently gets oversized ids written; code paths that catch the 400 to shorten or hash an id never run, and the emulator's document count and search results diverge from AWS's from that point on.
Fix: the domain data plane's document-write path — the id-length validation in front of the index/create handler, and the refusal serializer that must emit the action_request_validation_exception error object.
Traces: opensearch.document-id-over-512-bytes-rejected.

=== Cause 2 of 6: index.mapping.total_fields.limit is not enforced — a document introducing a field past the limit is indexed instead of refused ===
Failing check: opensearch.mapping-total-fields-limit-refuses-the-field-past-the-limit-rejected.
AWS: recorded behavior only. With the index's total-fields limit set to N, the document that dynamically maps field N is created (201) and the field appears in the mapping; the next document that would introduce field N+1 is refused with HTTP 400, error type `illegal_argument_exception` and reason `Limit of total fields [<N>] has been exceeded` (fixed text, with N taken from the index setting). The refused field is not added to the mapping, the refused document is not stored (GET answers 404 with found=false) and _count is unchanged.
Emulator: the over-the-limit document answers HTTP 201 with no error object (`the document adding a field past the limit answered (201, None, None)`), so the limit does not exist.
Why: a client that uses the total-fields limit as a guard against mapping explosion is never told it has been crossed, and its mapping and document set diverge from what AWS would hold.
Fix: the dynamic-mapping path of the domain data plane's index handler — the total-fields accounting against the index setting, and the illegal_argument_exception refusal it must raise before the document is written.
Traces: opensearch.mapping-total-fields-limit-refuses-the-field-past-the-limit-rejected.

=== Cause 3 of 6: index.max_terms_count is not enforced — an over-limit terms query is executed instead of refused ===
Failing check: opensearch.terms-query-over-max-terms-count-rejected.
AWS: recorded behavior only. On an index created with `index.max_terms_count: M`, a terms query naming M values runs and matches; a terms query naming M+1 values is refused with HTTP 400, error type `search_phase_execution_exception` whose first root_cause is type `query_shard_exception` with reason `failed to create query: The number of terms [<count>] used in the Terms Query request has exceeded the allowed maximum of [<M>]. This maximum can be set by changing the [index.max_terms_count] index level setting.` — fixed text apart from the submitted term count and the index's configured maximum. Raising the setting via PUT /<index>/_settings then admits the same query.
Emulator: the over-limit terms query answers HTTP 200 with no error at all (`a terms query one past the limit answered (200, None, None, None)`).
Why: a client that sizes its terms lists against this setting, or that handles the refusal by batching, is never refused; the emulator answers queries AWS rejects, so behavior under load/limit tuning cannot be exercised at all.
Fix: the search handler's terms-query builder in the domain data plane — the max_terms_count check against the index setting and the search_phase_execution_exception/query_shard_exception refusal shape.
Traces: opensearch.terms-query-over-max-terms-count-rejected.

=== Cause 4 of 6: external versioning is ignored — a write with version_type=external stores _version 1 instead of the supplied version, so no version conflict can ever be detected ===
Failing check: opensearch.external-version-not-above-stored-version-rejected.
AWS: recorded behavior only. A PUT /<index>/_doc/<id>?version_type=external&version=5 on a new document answers HTTP 201 with `_version: 5`; a subsequent external write whose version is not above the stored one is refused with HTTP 409, error type `version_conflict_engine_exception` and reason `[<id>]: version conflict, current version [<stored>] is higher or equal to the one provided [<submitted>]` (fixed text, with the document id, the stored version and the submitted version filled from the request and state). A higher external version then updates the document and sets _version to it.
Emulator: the first external write answers 201 but reports `_version: 1` — the supplied external version is discarded and an internal counter is used instead: {'_index': 'ledger', '_id': 'entry', '_version': 1, 'result': 'created', ...}. With the external version never stored, the whole conflict contract behind it is unreachable.
Why: a client that uses external versioning to make writes idempotent against an upstream source of truth (the usual CDC/replication pattern) gets stale writes silently applied instead of refused 409, and reads report a version number unrelated to the one it supplied.
Fix: the domain data plane's document-write version handling — honour version_type=external/external_gte by storing the supplied version, and raise the version_conflict_engine_exception refusal when the supplied version is not above (or, for external_gte, below) the stored one.
Traces: opensearch.external-version-not-above-stored-version-rejected.

=== Cause 5 of 6: the _update API refuses every scripted update with "scripted updates are not supported by this cluster" ===
Failing checks: opensearch.update-api-painless-script-increments-and-ctx-op-none-is-noop, opensearch.update-missing-document-without-upsert-rejected-while-upsert-and-scripted-upsert-create-it.
AWS: recorded behavior only. POST /<index>/_update/<id> with a `script` (painless) body answers HTTP 200 and applies the script — an increment updates the field and bumps _version, and a script that sets `ctx.op = 'none'` answers result `noop` leaving the document untouched. A script-only _update of a document that does not exist is refused with HTTP 404 (document_missing_exception); the same call with `upsert`/`scripted_upsert` creates it.
Emulator: every scripted _update is refused with HTTP 400 and the body {'error': {'root_cause': [{'type': 'illegal_argument_exception', 'reason': 'scripted updates are not supported by this cluster; send [doc] with the fields to change'}], 'type': 'illegal_argument_exception', 'reason': 'scripted updates are not supported by this cluster; send [doc] with the fields to change'}, 'status': 400} — an emulator-authored refusal AWS never sends. This both breaks the scripted-update contract and masks the missing-document contract: the script-only update of an absent document answers 400 with that message instead of 404.
Why: scripted updates are the standard way to do read-modify-write (counters, list append, conditional no-op) against OpenSearch; a client doing so is refused outright, and a client distinguishing "document missing" (404) from "bad request" (400) is told the wrong thing.
Fix: the _update handler of the domain data plane — a painless script evaluator for the update path (ctx._source mutation and ctx.op, including 'none' => result noop), the upsert/scripted_upsert branches, and the 404 document_missing_exception refusal for a script-only update of an absent document.
Traces: opensearch.update-api-painless-script-increments-and-ctx-op-none-is-noop, opensearch.update-missing-document-without-upsert-rejected-while-upsert-and-scripted-upsert-create-it.

=== Cause 6 of 6: a 100 MiB _bulk body is not accepted — the endpoint closes the connection mid-upload (broken pipe) instead of indexing it and refusing one byte more with 413 ===
Failing checks: opensearch.r8gd-large-bulk-body-of-100-mib-indexed-and-one-byte-more-rejected, opensearch.r8gd-medium-bulk-body-of-100-mib-indexed-and-one-byte-more-rejected.
AWS: recorded behavior only (documented at https://docs.aws.amazon.com/opensearch-service/latest/developerguide/limits.html). On these instance types the maximum HTTP request payload is 100 MiB: a POST /_bulk body of exactly 100 MiB is accepted, answers HTTP 200 with errors=false and its item status 201, and the document reads back; a body of 100 MiB + 1 byte is refused by the engine's HTTP layer with HTTP 413 and an EMPTY response body, and its document is not written (a subsequent GET answers 404 found=false and _count stays at 1).
Emulator: the request never gets a response at all — writing the body fails with `BrokenPipeError: [Errno 32] Broken pipe` from the socket send, i.e. the endpoint closes the connection while the body is being uploaded (the check sends `Expect: 100-continue` with an explicit Content-Length and streams the body after the interim response). Neither the at-limit acceptance nor the 413 refusal is reachable.
Why: a client that bulk-indexes near the documented payload limit gets a transport-level failure with no status code instead of either a 200 result document or a 413 it can split and retry on; request-size handling cannot be exercised on this emulator at all.
Fix: the domain data plane's HTTP body intake — accept a request body up to the per-instance-type payload limit (do not cap or close the connection below it), and refuse one byte more with HTTP 413 and an empty body rather than resetting the connection.
Traces: opensearch.r8gd-large-bulk-body-of-100-mib-indexed-and-one-byte-more-rejected, opensearch.r8gd-medium-bulk-body-of-100-mib-indexed-and-one-byte-more-rejected.

## Evidence
Cause 1 — opensearch.document-id-over-512-bytes-rejected (mismatch):
  Expected (AWS, recorded): PUT /<index>/_doc/<513-byte id>?refresh=true => HTTP 400, error.type "action_request_validation_exception", error.reason "Validation Failed: 1: id [<id>] is too long, must be no longer than 512 bytes but was: 513;"; document not stored.
  Actual (emulator): AssertionError: a 513-byte id answered (201, None) with reason None  (the 512-byte id leg passed.)

Cause 2 — opensearch.mapping-total-fields-limit-refuses-the-field-past-the-limit-rejected (mismatch):
  Expected (AWS, recorded): (400, "illegal_argument_exception", "Limit of total fields [<limit>] has been exceeded"); the new field is not mapped and the document is not stored.
  Actual (emulator): AssertionError: the document adding a field past the limit answered (201, None, None)

Cause 3 — opensearch.terms-query-over-max-terms-count-rejected (mismatch):
  Expected (AWS, recorded): (400, "search_phase_execution_exception", root_cause[0].type "query_shard_exception", reason "failed to create query: The number of terms [<count>] used in the Terms Query request has exceeded the allowed maximum of [<max_terms_count>]. This maximum can be set by changing the [index.max_terms_count] index level setting.").
  Actual (emulator): AssertionError: a terms query one past the limit answered (200, None, None, None)

Cause 4 — opensearch.external-version-not-above-stored-version-rejected (mismatch):
  Expected (AWS, recorded): the first write with version_type=external&version=5 answers 201 with _version 5; a repeat at version 5 or 3 is refused (409, "version_conflict_engine_exception", "[<id>]: version conflict, current version [5] is higher or equal to the one provided [<submitted>]").
  Actual (emulator): AssertionError: the first external write at version 5 answered 201: {'_index': 'ledger', '_id': 'entry', '_version': 1, 'result': 'created', '_shards': {'total': 1, 'successful': 1, 'failed': 0}, '_seq_no': 0, '_primary_term': 1}  — the supplied external version is dropped, so the conflict legs are unreachable.

Cause 5 — opensearch.update-api-painless-script-increments-and-ctx-op-none-is-noop and opensearch.update-missing-document-without-upsert-rejected-while-upsert-and-scripted-upsert-create-it (both mismatch):
  Expected (AWS, recorded): a scripted _update answers HTTP 200 (increment applied, ctx.op='none' => result "noop"); a script-only _update of a missing document answers HTTP 404.
  Actual (emulator), identical body on both checks: HTTP 400 {'error': {'root_cause': [{'type': 'illegal_argument_exception', 'reason': 'scripted updates are not supported by this cluster; send [doc] with the fields to change'}], 'type': 'illegal_argument_exception', 'reason': 'scripted updates are not supported by this cluster; send [doc] with the fields to change'}, 'status': 400}
    AssertionError: scripted _update answered HTTP 400, expected 200
    AssertionError: script-only _update of missing 'p1' answered HTTP 400, expected 404

Cause 6 — opensearch.r8gd-large-... and opensearch.r8gd-medium-bulk-body-of-100-mib-indexed-and-one-byte-more-rejected (both error):
  Expected (AWS, recorded): POST /_bulk with a body of exactly 100 MiB => HTTP 200, errors=false, items[0].index.status 201; 100 MiB + 1 => HTTP 413 with an empty body, document unwritten, _count 1.
  Actual (emulator): no HTTP response — the connection is closed while the body is being sent:
    File "ssl.py", line 1223, in sendall / line 1192, in send
    BrokenPipeError: [Errno 32] Broken pipe
  (Domain creation, GET /, and the index PUT before it all succeeded, so the failure is specific to the large request body.)

## Steps to Reproduce
1. git clone the repo and run run_behavioral_suite so the emulator is built and serving.
2. Create a single-node domain (EngineVersion OpenSearch_2.19 / 2.11, t3.small.search or r8gd.*.search, AccessPolicies allowing es:ESHttp* for the account root), wait for DescribeDomain to publish an endpoint, and send SigV4-signed (service "es") requests to it.
3. Cause 1: PUT /<index>/_doc/<512-byte id> (expect 201), then PUT /<index>/_doc/<513-byte id>?refresh=true. Observe 201 instead of 400 action_request_validation_exception. Replay: opensearch.document-id-over-512-bytes-rejected.
4. Cause 2: create an index with index.mapping.total_fields.limit = N, index documents until N fields are mapped, then index one introducing field N+1. Observe 201 instead of 400 illegal_argument_exception "Limit of total fields [N] has been exceeded". Replay: opensearch.mapping-total-fields-limit-refuses-the-field-past-the-limit-rejected.
5. Cause 3: create an index with settings.index.max_terms_count = M and a keyword field, index M+1 documents, then POST /<index>/_search with a terms query naming M+1 values. Observe 200 instead of 400 search_phase_execution_exception. Replay: opensearch.terms-query-over-max-terms-count-rejected.
6. Cause 4: PUT /<index>/_doc/<id>?version_type=external&version=5. Observe _version 1 in the 201 response; repeat at version 5 and 3 and observe no 409 version_conflict_engine_exception. Replay: opensearch.external-version-not-above-stored-version-rejected.
7. Cause 5: POST /<index>/_update/<id> with {"script": {"lang": "painless", "source": "ctx._source.n += params.by", "params": {"by": 1}}} on an existing document, and the same script-only body on a missing id. Observe HTTP 400 "scripted updates are not supported by this cluster" instead of 200 and 404 respectively. Replay: opensearch.update-api-painless-script-increments-and-ctx-op-none-is-noop, opensearch.update-missing-document-without-upsert-rejected-while-upsert-and-scripted-upsert-create-it.
8. Cause 6: on an r8gd.large.search / r8gd.medium.search domain with EnforceHTTPS, POST /_bulk with Expect: 100-continue and a 104857600-byte NDJSON body. Observe the connection is closed mid-send (BrokenPipeError) instead of HTTP 200; then try 104857601 bytes and observe no HTTP 413. Replay: opensearch.r8gd-large-bulk-body-of-100-mib-indexed-and-one-byte-more-rejected, opensearch.r8gd-medium-bulk-body-of-100-mib-indexed-and-one-byte-more-rejected.
