Issue-Source: trace-sweep-divergence
Issue-Trace: s3vectors-list-indexes-max-results-bounds
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3vectors-list-indexes-max-results-bounds s3vectors-list-indexes-prefix-length-bounds
Issue-Shape-Id: com.amazonaws.s3vectors#S3Vectors
Issue-Key: s3vectors|ListIndexes|2xx->2xx|$.indexes[*].creationTime
Issue-Finder-Service: com.amazonaws.s3vectors#S3Vectors
Issue-Trace-Services: com.amazonaws.s3vectors#S3Vectors
Issue-Commit: 5200948b8806c205a36235c0cc14b77f96f8b520

# s3vectors ListIndexes serves indexes[].creationTime in a timestamp form the service never emits

> _Note: this issue was identified against the code base at commit `5200948b8806c205a36235c0cc14b77f96f8b520`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListIndexes

## Description
ONE net-new root cause found by the WIRE replay on the s3vectors list-index read path. The cluster was reported with an EMPTY stub_path and an EMPTY owned_by, so no filed issue carries its replay key.

Related but NOT covering: the open issue 20261103T033818Z-s3vectors-read-paths-serve-internal-values-on-the.md files the same serialized-timestamp fault on the two SINGLE-resource reads (GetVectorBucket.vectorBucket.creationTime and GetIndex.index.creationTime). It does not name ListIndexes, does not carry this fixture step, and the LIST path builds its own IndexSummary elements, so closing that issue does not close this one. If a shared timestamp helper is introduced there, this path must be made to use it.

Model consulted: services/service-com-amazonaws-s3vectors-s3vectors/smithy-model/com-amazonaws-s3vectors-s3vectors.json (S3Vectors, protocol restJson1).

=== Cause 1 of 1: ListIndexes' indexes[].creationTime is emitted as the raw system-clock reading with sub-second fraction instead of the serialized form the service uses ===
AWS: Smithy models ListIndexes (POST /ListIndexes, http code 200, @paginated inputToken/outputToken nextToken, items `indexes`, pageSize maxResults) with required output member `indexes` targeting ListIndexesOutputList of IndexSummary. Smithy: IndexSummary.creationTime targets Timestamp, is @required, doc "Date and time when the vector index was created.", and carries NO @timestampFormat override — so under restJson1 the member is serialized as an epoch-seconds number. Recorded behavior only for the exact lexical form: the recorded ListIndexes responses carry creationTime in the epoch-seconds form the fixture asserts as a SHAPE (the instant itself is explicitly NOT asserted and is NOT part of this finding), and the emulator's value does not conform to that shape.
Emulator: ListIndexes answers HTTP 200 (correct status, correct membership and ordering of the page) with each element's creationTime emitted as the replay host's raw clock reading carrying sub-second fractional precision (seven fractional digits observed), rather than the whole epoch-seconds value the recordings carry. Hypothesis: the list handler serializes its stored SystemTime/f64 field straight into the JSON body instead of passing it through the restJson1 timestamp serializer, which is why the fractional component appears — the same shape of defect the single-resource reads show.
Why: creationTime is a @required member of every IndexSummary, so every client that lists indexes deserializes it on every element, and a listing is the first call most tooling makes. A consumer with a stricter timestamp reader (an integer-typed field, a schema-validating proxy, a generated SDK whose deserializer rejects a fractional epoch, a log pipeline, or a diff against a recorded response) rejects or mis-reads a value whose form the service never emits, and anything that round-trips or compares the member sees a difference that is not about the instant. Because the fault is on the paginated list path, EVERY element of EVERY page is affected, not one resource. Note explicitly: the per-run clock INSTANT is not the claim and must not be asserted by a fix; the serialized FORM is.
Fix: the ListIndexes read path's timestamp serialization — the handler that builds IndexSummary elements in the s3vectors crate (services/service-com-amazonaws-s3vectors-s3vectors/src/ops/list_indexes.rs) and the creation-instant field it reads off the index record in crate::state. Emit the member through the restJson1 epoch-seconds timestamp serializer in the form the recordings carry, for every element of every page.
Traces: s3vectors-list-indexes-max-results-bounds#task#3 (representative), s3vectors-list-indexes-max-results-bounds#task#4, s3vectors-list-indexes-prefix-length-bounds#task#4 — three steps in the same cluster, two fixtures.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 95 fixtures replayed, 658 steps, 632 passed, 26 mismatched, 0 blocked, 0 errored (score 96.0%, emulator_up true, bootstrap_signal false). This cluster was reported with stub_path "" and owned_by [] (the other three s3vectors clusters in the same run are owned by 20261103T033818Z-s3vectors-read-paths-serve-internal-values-on-the.md and are not refiled here).

Cause 1 (representative) — ListIndexes, fixture s3vectors-list-indexes-max-results-bounds, step task#3. Status expected 200, got 200 (the status is correct). Diverging member: $.indexes[0].creationTime — value_mismatch, expected '<shaped-not-asserted>' (the recorded epoch-seconds form; the instant is deliberately not asserted), got 1798563422.2996783, i.e. an epoch-seconds value carrying seven fractional digits of the replay host's system clock. divergence_key: service=s3vectors|ListIndexes|status=200->200|keys=$.indexes[0].creationTime. affected_count 3: s3vectors-list-indexes-max-results-bounds#task#3, s3vectors-list-indexes-max-results-bounds#task#4, s3vectors-list-indexes-prefix-length-bounds#task#4.

The numeric instant above (1798563422.2996783) is this replay's clock and is NOT a requirement; a fix must not pin it. What diverges and what must be fixed is the serialized FORM of the required timestamp member on the list path. No HTTP status, error code or error message diverges in this cluster — the response is a 200 with the right indexes, wrongly serialized.

## Steps to Reproduce
0. git_clone, then replay_wire_corpus and read the s3vectors clusters. The grounding wire step is s3vectors-list-indexes-max-results-bounds#task#3; s3vectors-list-indexes-max-results-bounds#task#4 and s3vectors-list-indexes-prefix-length-bounds#task#4 are the other members of the same cluster and should also be re-replayed to confirm the fix.
1. Setup: POST /CreateVectorBucket with a fresh lower-case bucket name, then POST /CreateIndex two or more times (dataType float32, dimension e.g. 123, distanceMetric cosine) with distinct index names so a listing returns multiple summaries.
2. POST /ListIndexes with vectorBucketName set (optionally maxResults within 1..500, or prefix within 1..63, as the two fixtures do).
3. Read $.indexes[0].creationTime (and every other element's) and compare its serialized form with the recorded fixture's form: the recordings carry a whole epoch-seconds value, the emulator emits the raw clock reading with a sub-second fraction.
4. Repeat with a maxResults smaller than the number of indexes so a second page is fetched, and check the elements of that page too — the fault is on every element of every page.
