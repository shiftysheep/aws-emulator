// SPDX-License-Identifier: CC0-1.0

//! `Retrieve` over the vectors a CALLER put into the knowledge base's own bound index,
//! end to end over HTTP through the router production uses.
//!
//! THE RULE UNDER TEST: a retrieval reports one result per vector of the index the knowledge
//! base's `storageConfiguration` binds it to that carries the chunk text the OWNING store
//! records a knowledge-base chunk's text under — `AMAZON_BEDROCK_TEXT` for an Amazon S3
//! Vectors index — projecting that text into `content.text`, nearest the query first, and
//! reporting the provenance members (`location`, `documentId`) only for the vectors that
//! record provenance. The index IS where such a knowledge base's content lives, so a vector
//! is a chunk whoever wrote it: this suite writes them the way a client does, with the
//! embedding model's own `InvokeModel` and the vector store's own `PutVectors`, and never
//! through an ingestion of this emulator. A vector carrying no chunk text at all is no chunk
//! of the knowledge base and is not reported.
//!
//! The rows span what that rule generalises over: how many vectors the index holds, which of
//! them the query is nearest, how many of them carry no chunk text, and which provenance each
//! vector records (none, an object-store source, a custom document id).
//!
//! The same answer's PAGINATION is checked over this store too: the whole answer fits one
//! response, so no `nextToken` is handed out and a request carrying one this service never
//! issued is answered exactly as the tokenless request.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagent_amazonbedrockagentbuildtimelambda::state::ingestion_index as index_fields;
use service_com_amazonaws_bedrockagent_amazonbedrockagentbuildtimelambda::state::{
    S3_VECTORS_CHUNK_TEXT_METADATA_KEY, SOURCE_URI_METADATA_KEY,
};

use crate::sessions::{call, REGION};

/// A role ARN matching the Bedrock Agent plane's modelled `KnowledgeBaseRoleArn`.
const KB_ROLE: &str =
    "arn:aws:iam::000000000000:role/service-role/AmazonBedrockExecutionRoleForKnowledgeBase";

/// The embedding model the knowledge base is configured with, and the model every vector
/// below is embedded by — the same one, as AWS requires of a knowledge base's index.
const EMBEDDING_MODEL_ID: &str = "amazon.titan-embed-text-v2:0";

/// That model's ARN, as the modelled `BedrockEmbeddingModelArn` spells one.
const EMBEDDING_MODEL_ARN: &str =
    "arn:aws:bedrock:us-west-2::foundation-model/amazon.titan-embed-text-v2:0";

/// The number of values the model above answers, which is the dimension the index holds.
const EMBEDDING_DIMENSION: u32 = 1024;

/// The `KnowledgeBaseStatus` a knowledge base ready to be queried reports.
const KNOWLEDGE_BASE_ACTIVE: &str = "ACTIVE";

/// How long a setup waits for the knowledge base to reach [`KNOWLEDGE_BASE_ACTIVE`]: far
/// above the span the Bedrock Agent plane's clock owes a create it accepted, so a loaded
/// host converges too.
const ACTIVE_DEADLINE: Duration = Duration::from_secs(90);

/// How long one poll waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// One emulator: a router over one shared engine carrying the three services a client needs
/// to populate an index and query it — the embedding model's runtime, the vector store, and
/// the Bedrock Agent plane that owns the knowledge base — beside the retrieval plane itself.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_bedrockagentruntime_amazonbedrockagentruntimeservice::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_bedrockagent_amazonbedrockagentbuildtimelambda::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_bedrockruntime_amazonbedrockfrontendservice::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_s3vectors_s3vectors::EmulatedService::new(Arc::clone(&engine)),
        );
        Self { router }
    }

    /// One Amazon S3 Vectors call over its own `restJson1` wire.
    async fn s3vectors(&self, path: &str, body: &Value) -> (u16, Value) {
        let host = format!("s3vectors.{REGION}.amazonaws.com");
        let payload = Bytes::from(serde_json::to_vec(body).expect("the test body serializes"));
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{host}{path}"))
            .header("host", &host)
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20261021/{REGION}/s3vectors/\
                     aws4_request, SignedHeaders=host, Signature=0000"
                ),
            )
            .body(payload)
            .expect("the test request builds");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let payload = response.into_body();
        let parsed = if payload.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&payload).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// The vector the embedding model answers for `text`, read off `InvokeModel` — the
    /// surface AWS publishes an embedding on, and the call a client makes before putting a
    /// chunk into the index itself.
    async fn embedding(&self, case: &str, text: &str) -> Vec<Value> {
        let (status, body) = call(
            &self.router,
            "POST",
            &format!("/model/{}/invoke", EMBEDDING_MODEL_ID.replace(':', "%3A")),
            json!({
                "inputText": text,
                "dimensions": EMBEDDING_DIMENSION,
                "normalize": true,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected InvokeModel({EMBEDDING_MODEL_ID:?}) to answer a vector, \
             got {status} {body:?}"
        );
        body["embedding"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no embedding in {body:?}"))
            .clone()
    }

    /// Create the vector bucket and the index inside it the way a client does, and answer
    /// the index's ARN as `GetIndex` reports it.
    async fn index(&self, case: &str, bucket: &str, index: &str) -> String {
        for (path, body) in [
            ("/CreateVectorBucket", json!({ "vectorBucketName": bucket })),
            (
                "/CreateIndex",
                json!({
                    "vectorBucketName": bucket,
                    "indexName": index,
                    "dataType": "float32",
                    "dimension": EMBEDDING_DIMENSION,
                    "distanceMetric": "cosine",
                    // The two keys an index serving a knowledge base holds its chunk text and
                    // its source metadata under are not filterable
                    // (`smithy_query(query="shape",shape="MetadataConfiguration")`).
                    "metadataConfiguration": {
                        "nonFilterableMetadataKeys": [
                            S3_VECTORS_CHUNK_TEXT_METADATA_KEY,
                            "AMAZON_BEDROCK_METADATA",
                        ],
                    },
                }),
            ),
        ] {
            let (status, answered) = self.s3vectors(path, &body).await;
            assert_eq!(
                status, 200,
                "case {case:?}: setup {path} must succeed, got {status} {answered:?}"
            );
        }
        let (status, answered) = self
            .s3vectors(
                "/GetIndex",
                &json!({ "vectorBucketName": bucket, "indexName": index }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: setup GetIndex must succeed, got {status} {answered:?}"
        );
        answered["index"]["indexArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no indexArn in {answered:?}"))
            .to_string()
    }

    /// Put one vector of `text` into the index, carrying `metadata` — the call a client
    /// makes to populate a knowledge base's index itself.
    async fn put_vector(
        &self,
        case: &str,
        bucket: &str,
        index: &str,
        key: &str,
        text: &str,
        metadata: Value,
    ) {
        let data = self.embedding(case, text).await;
        let (status, answered) = self
            .s3vectors(
                "/PutVectors",
                &json!({
                    "vectorBucketName": bucket,
                    "indexName": index,
                    "vectors": [{
                        "key": key,
                        "data": { "float32": data },
                        "metadata": metadata,
                    }],
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: setup PutVectors({key:?}) must succeed, got {status} {answered:?}"
        );
    }

    /// Create a knowledge base bound to `index_arn` and answer its id once the plane reports
    /// it ready to be queried.
    async fn knowledge_base(&self, case: &str, name: &str, index_arn: &str) -> String {
        let (status, body) = call(
            &self.router,
            "PUT",
            "/knowledgebases/",
            json!({
                "name": name,
                "roleArn": KB_ROLE,
                "knowledgeBaseConfiguration": {
                    "type": "VECTOR",
                    "vectorKnowledgeBaseConfiguration": {
                        "embeddingModelArn": EMBEDDING_MODEL_ARN,
                    },
                },
                "storageConfiguration": {
                    "type": "S3_VECTORS",
                    "s3VectorsConfiguration": { "indexArn": index_arn },
                },
            }),
        )
        .await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected CreateKnowledgeBase -> 202, got {status} {body:?}"
        );
        let identifier = body["knowledgeBase"]["knowledgeBaseId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no knowledgeBaseId in {body:?}"))
            .to_string();
        let deadline = std::time::Instant::now() + ACTIVE_DEADLINE;
        loop {
            let (status, body) = call(
                &self.router,
                "GET",
                &format!("/knowledgebases/{identifier}"),
                Value::Null,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected GetKnowledgeBase -> 200, got {status} {body:?}"
            );
            if body["knowledgeBase"]["status"].as_str() == Some(KNOWLEDGE_BASE_ACTIVE) {
                return identifier;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "case {case:?}: expected the knowledge base to reach \
                 {KNOWLEDGE_BASE_ACTIVE:?}, got {body:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// Retrieve from `identifier` with `query`, carrying `next_token` where a row names one,
    /// and answer the whole response document once the call is known to have succeeded and
    /// handed out no token of its own.
    async fn answer(
        &self,
        case: &str,
        identifier: &str,
        query: &str,
        next_token: Option<&str>,
    ) -> Value {
        let mut body = json!({ "retrievalQuery": { "text": query } });
        if let Some(token) = next_token {
            body["nextToken"] = json!(token);
        }
        let (status, answer) = call(
            &self.router,
            "POST",
            &format!("/knowledgebases/{identifier}/retrieve"),
            body,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Retrieve to answer 200, got {status} {answer:?}"
        );
        assert!(
            answer.get("nextToken").is_none_or(Value::is_null),
            "case {case:?}: a complete answer hands out no nextToken, got {answer:?}"
        );
        answer
    }

    /// Retrieve from `identifier` with `query`, asserting the call succeeded and handed out
    /// no token, and answer the `retrievalResults` list.
    async fn results(&self, case: &str, identifier: &str, query: &str) -> Vec<Value> {
        let answer = self.answer(case, identifier, query, None).await;
        answer["retrievalResults"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no retrievalResults in {answer:?}"))
            .clone()
    }
}

/// The text one result carries as its content.
fn text_of(case: &str, result: &Value) -> String {
    result["content"]["text"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no content.text in {result:?}"))
        .to_string()
}

/// One vector's metadata document, from the field names and values a row names: every field
/// a knowledge base records with a chunk is a string.
fn metadata(fields: &[(&str, &str)]) -> Value {
    Value::Object(
        fields
            .iter()
            .map(|(field, value)| ((*field).to_string(), json!(value)))
            .collect(),
    )
}

/// The metadata holding only the chunk's text, which is what a client that indexes its own
/// chunks writes beside the vector.
fn text_metadata(text: &str) -> Value {
    metadata(&[(S3_VECTORS_CHUNK_TEXT_METADATA_KEY, text)])
}

/// One vector of a row: the key it is held under, the passage it carries, the metadata it
/// carries beside the vector, and whether a retrieval must report it as a chunk.
struct StoredVector {
    key: &'static str,
    text: &'static str,
    metadata: Value,
    is_chunk: bool,
}

/// The passages every row below indexes, and the query each is ranked against: the first
/// shares most of the query's terms, the others share few or none.
const LIGHTHOUSE: &str = "The harbour lighthouse is painted red and white.";
const FERRY: &str = "The ferry leaves the northern pier every two hours.";
const SOUP: &str = "Lentil soup is served on Tuesday and squash on Thursday.";
const QUERY: &str = "which colour is the harbour lighthouse";

/// RULE: every vector of the bound index that carries the store's chunk text is reported as
/// a result, with that text as the result's content and the nearest to the query first; a
/// vector carrying no chunk text is not reported.
#[tokio::test]
async fn retrieve_reports_every_vector_of_the_bound_index_that_carries_a_chunk_text() {
    // (case, the vectors the index holds, the passage the query is nearest)
    let rows: Vec<(&str, Vec<StoredVector>, &str)> = vec![
        (
            "one chunk",
            vec![StoredVector {
                key: "lighthouse",
                text: LIGHTHOUSE,
                metadata: text_metadata(LIGHTHOUSE),
                is_chunk: true,
            }],
            LIGHTHOUSE,
        ),
        (
            "three chunks, the query nearest the first",
            vec![
                StoredVector {
                    key: "lighthouse",
                    text: LIGHTHOUSE,
                    metadata: text_metadata(LIGHTHOUSE),
                    is_chunk: true,
                },
                StoredVector {
                    key: "ferry",
                    text: FERRY,
                    metadata: text_metadata(FERRY),
                    is_chunk: true,
                },
                StoredVector {
                    key: "soup",
                    text: SOUP,
                    metadata: text_metadata(SOUP),
                    is_chunk: true,
                },
            ],
            LIGHTHOUSE,
        ),
        (
            "three chunks written in another order",
            vec![
                StoredVector {
                    key: "soup",
                    text: SOUP,
                    metadata: text_metadata(SOUP),
                    is_chunk: true,
                },
                StoredVector {
                    key: "ferry",
                    text: FERRY,
                    metadata: text_metadata(FERRY),
                    is_chunk: true,
                },
                StoredVector {
                    key: "lighthouse",
                    text: LIGHTHOUSE,
                    metadata: text_metadata(LIGHTHOUSE),
                    is_chunk: true,
                },
            ],
            LIGHTHOUSE,
        ),
        (
            "a chunk beside a vector carrying no chunk text at all",
            vec![
                StoredVector {
                    key: "lighthouse",
                    text: LIGHTHOUSE,
                    metadata: text_metadata(LIGHTHOUSE),
                    is_chunk: true,
                },
                StoredVector {
                    key: "unrelated",
                    text: FERRY,
                    metadata: metadata(&[("purpose", "a vector of some other workload")]),
                    is_chunk: false,
                },
            ],
            LIGHTHOUSE,
        ),
        (
            "a chunk whose metadata carries the source it was read from",
            vec![
                StoredVector {
                    key: "lighthouse",
                    text: LIGHTHOUSE,
                    metadata: metadata(&[
                        (S3_VECTORS_CHUNK_TEXT_METADATA_KEY, LIGHTHOUSE),
                        (SOURCE_URI_METADATA_KEY, "s3://harbour-docs/lighthouse.txt"),
                    ]),
                    is_chunk: true,
                },
                StoredVector {
                    key: "ferry",
                    text: FERRY,
                    metadata: text_metadata(FERRY),
                    is_chunk: true,
                },
            ],
            LIGHTHOUSE,
        ),
    ];

    for (case, vectors, nearest) in rows {
        let emulator = Emulator::new();
        let bucket = "caller-populated-vectors";
        let index = "caller-populated-index";
        let index_arn = emulator.index(case, bucket, index).await;
        for vector in &vectors {
            emulator
                .put_vector(
                    case,
                    bucket,
                    index,
                    vector.key,
                    vector.text,
                    vector.metadata.clone(),
                )
                .await;
        }
        let knowledge_base = emulator
            .knowledge_base(case, "caller-populated-kb", &index_arn)
            .await;

        let results = emulator.results(case, &knowledge_base, QUERY).await;
        let mut reported: Vec<String> = results
            .iter()
            .map(|result| text_of(case, result))
            .collect();
        let mut expected: Vec<String> = vectors
            .iter()
            .filter(|vector| vector.is_chunk)
            .map(|vector| vector.text.to_string())
            .collect();
        reported.sort();
        expected.sort();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the chunks the bound index holds, got {results:?}"
        );
        assert_eq!(
            results.first().map(|result| text_of(case, result)),
            Some(nearest.to_string()),
            "case {case:?}: expected the passage nearest the query first, got {results:?}"
        );
        let scores: Vec<f64> = results
            .iter()
            .map(|result| {
                result["score"]
                    .as_f64()
                    .unwrap_or_else(|| panic!("case {case:?}: no score in {result:?}"))
            })
            .collect();
        assert!(
            scores.windows(2).all(|pair| pair[0] >= pair[1]),
            "case {case:?}: expected the results ordered best match first, got scores {scores:?}"
        );
        assert!(
            scores.iter().all(|score| (0.0..=1.0).contains(score)),
            "case {case:?}: every score lies in [0, 1], got {scores:?}"
        );
    }
}

/// RULE: the provenance members are reported for the vectors that RECORD provenance and left
/// absent for the ones that do not — nothing is invented for a chunk the store holds no
/// source of.
#[tokio::test]
async fn a_chunk_is_cited_only_where_the_stored_vector_records_its_provenance() {
    let source_uri = "s3://harbour-docs/lighthouse.txt";
    let document_id = "lighthouse-handbook";
    // (the key, the passage, the metadata it carries, the documentId a result must report)
    let vectors: Vec<(&str, &str, Value, Option<&str>)> = vec![
        (
            "from-an-object-store",
            LIGHTHOUSE,
            metadata(&[
                (S3_VECTORS_CHUNK_TEXT_METADATA_KEY, LIGHTHOUSE),
                (SOURCE_URI_METADATA_KEY, source_uri),
            ]),
            Some(source_uri),
        ),
        (
            "pushed-straight-in",
            FERRY,
            metadata(&[
                (S3_VECTORS_CHUNK_TEXT_METADATA_KEY, FERRY),
                (index_fields::DOCUMENT_ID_METADATA_KEY, document_id),
            ]),
            Some(document_id),
        ),
        ("no-provenance-at-all", SOUP, text_metadata(SOUP), None),
    ];

    let case = "one chunk per form of provenance";
    let emulator = Emulator::new();
    let bucket = "provenance-vectors";
    let index = "provenance-index";
    let index_arn = emulator.index(case, bucket, index).await;
    for (key, text, metadata, _) in &vectors {
        emulator
            .put_vector(case, bucket, index, key, text, metadata.clone())
            .await;
    }
    let knowledge_base = emulator
        .knowledge_base(case, "provenance-kb", &index_arn)
        .await;
    let results = emulator.results(case, &knowledge_base, QUERY).await;
    assert_eq!(
        results.len(),
        vectors.len(),
        "case {case:?}: expected one result per stored chunk, got {results:?}"
    );

    for (key, text, _, document) in &vectors {
        let result = results
            .iter()
            .find(|result| text_of(case, result) == *text)
            .unwrap_or_else(|| panic!("case {case:?}: no result for {key:?} in {results:?}"));
        assert_eq!(
            result["documentId"].as_str(),
            *document,
            "case {case:?}: expected the documentId {document:?} for {key:?}, got {result:?}"
        );
        match document {
            // The provenance the vector records is reported as the location the citation
            // names, in the member the form of the address belongs to.
            Some(address) if address.starts_with("s3://") => assert_eq!(
                result["location"]["s3Location"]["uri"].as_str(),
                Some(*address),
                "case {case:?}: expected {key:?} to cite {address:?}, got {result:?}"
            ),
            Some(address) => assert_eq!(
                result["location"]["customDocumentLocation"]["id"].as_str(),
                Some(*address),
                "case {case:?}: expected {key:?} to cite {address:?}, got {result:?}"
            ),
            // Nothing is invented for a chunk the store holds no provenance of: the member
            // is absent, and so is the metadata map, which the model gives no empty form.
            None => {
                assert!(
                    result.get("location").is_none(),
                    "case {case:?}: expected no location for {key:?}, got {result:?}"
                );
                assert!(
                    result.get("metadata").is_none(),
                    "case {case:?}: expected no metadata for {key:?}, got {result:?}"
                );
            }
        }
    }
}

/// RULE (the pagination half of the same answer): a retrieval whose whole answer fits one
/// response hands out no `nextToken`, so a request carrying a well-formed token this service
/// never issued is answered exactly as the same request without one — every chunk of the
/// bound index, in the same order, and no `nextToken` of its own. The chunks of a
/// caller-populated index are reported from the index itself, so this leg is checked over
/// that store too and not only over the one an ingestion of this emulator wrote.
///
/// The token forms are the ones the suite that checks this rule on the other store spans
/// (`tests/all/unissued_pagination_token.rs`): a cached base64 cursor, the published minimum
/// and maximum `NextToken` lengths, and the punctuation a cursor of another service spells
/// (`smithy_query(query="operation",operation="Retrieve")` -> nextToken length 1..2048,
/// pattern `^\S*$`).
#[tokio::test]
async fn an_unissued_token_is_answered_as_the_tokenless_retrieval_of_the_bound_index() {
    let case = "three caller-written chunks";
    let emulator = Emulator::new();
    let bucket = "unissued-token-vectors";
    let index = "unissued-token-index";
    let index_arn = emulator.index(case, bucket, index).await;
    for (key, text) in [
        ("lighthouse", LIGHTHOUSE),
        ("ferry", FERRY),
        ("soup", SOUP),
    ] {
        emulator
            .put_vector(case, bucket, index, key, text, text_metadata(text))
            .await;
    }
    let knowledge_base = emulator
        .knowledge_base(case, "unissued-token-kb", &index_arn)
        .await;

    let baseline = emulator.answer(case, &knowledge_base, QUERY, None).await;
    assert_eq!(
        baseline["retrievalResults"].as_array().map(Vec::len),
        Some(3),
        "case {case:?}: expected the three chunks the bound index holds, got {baseline:?}"
    );

    for (token_case, token) in crate::unissued_pagination_token::unissued_tokens() {
        let answered = emulator
            .answer(token_case, &knowledge_base, QUERY, Some(&token))
            .await;
        assert_eq!(
            answered, baseline,
            "case {token_case:?}: expected the answer the tokenless retrieval gives, got \
             {answered:?}"
        );
    }
}
