// SPDX-License-Identifier: CC0-1.0

//! The fixture every Connect suite in this target drives, and the helpers more than one
//! of them needs.
//!
//! One emulator, one region, with the Connect service mounted, reached over HTTP through
//! the same `MultiServiceRouter` the emulator serves with. The region travels in the
//! SigV4 credential scope, which is also how the handlers learn which region to mint
//! ARNs in.
//!
//! A suite adds its own operation helpers in its own file, as an `impl Connect` block
//! there: this module holds only what two or more suites share, so no suite stands up a
//! second copy of the emulator fixture.

use std::collections::BTreeMap;
use std::sync::Arc;

use bytes::Bytes;
use engine::InMemoryEngine;
use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::EmulatedService;
use sha2::{Digest, Sha256};
use smithy_server_runtime::MultiServiceRouter;

/// One answered request: the HTTP status, the `x-amzn-errortype` error code restJson1
/// names a modelled error shape with (empty on a success), and the parsed JSON body.
pub(crate) struct Answer {
    pub(crate) status: u16,
    pub(crate) error_code: String,
    pub(crate) body: Value,
}

/// What a request to a URL this emulator PUBLISHED answered: the status, the raw body, the
/// `content-type` and `content-disposition` it was served under, and the error code a refusal
/// of the plane names.
pub(crate) struct Followed {
    pub(crate) status: u16,
    pub(crate) body: Vec<u8>,
    #[allow(dead_code)]
    pub(crate) content_type: Option<String>,
    #[allow(dead_code)]
    pub(crate) content_disposition: Option<String>,
    #[allow(dead_code)]
    pub(crate) error_code: String,
}

/// The mounted emulator a suite sends requests to.
pub(crate) struct Connect {
    router: MultiServiceRouter,
    region: String,
    engine: Arc<InMemoryEngine>,
}

impl Default for Connect {
    fn default() -> Self {
        Self::in_region("us-east-1")
    }
}

impl Connect {
    pub(crate) fn in_region(region: &str) -> Self {
        let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self {
            router,
            region: region.to_string(),
            engine,
        }
    }

    /// Connect and Amazon S3 on ONE engine, the shape `core/router/src/lib.rs` mounts them
    /// in — for a suite whose operation reads an object out of the account's object store,
    /// so the objects it reads are the ones S3's own surface was asked to hold.
    pub(crate) fn with_object_store() -> Self {
        let mut connect = Self::default();
        connect.router.register_service(
            service_com_amazonaws_s3_amazons3::EmulatedService::new(Arc::clone(&connect.engine)),
        );
        connect
    }

    /// One path-style Amazon S3 request, answered as `(status, body)` — the one place a
    /// suite of this crate builds an S3 request, so a write that must succeed and one whose
    /// refusal is the point cannot disagree about how it is addressed or signed. The
    /// signature is never checked: the router has request authentication off.
    pub(crate) async fn s3_send(&self, method: &str, uri: &str, body: &[u8]) -> (u16, String) {
        let (status, answered) = self.s3_fetch(method, uri, body).await;
        (status, String::from_utf8_lossy(&answered).to_string())
    }

    /// The same call, answered as the RAW bytes the object store served — for a suite whose
    /// object is binary, where reading the answer as text would rewrite it.
    pub(crate) async fn s3_fetch(&self, method: &str, uri: &str, body: &[u8]) -> (u16, Vec<u8>) {
        let host = format!("s3.{}.amazonaws.com", self.region);
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{uri}"))
            .header("host", host.clone())
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=TESTKEY/20240101/{}/s3/aws4_request, \
                     SignedHeaders=host, Signature=abc",
                    self.region
                ),
            )
            .body(Bytes::copy_from_slice(body))
            .expect("a well-formed test request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        (status, response.into_body().to_vec())
    }

    /// One path-style Amazon S3 request that must be served.
    pub(crate) async fn s3_ok(&self, case: &str, method: &str, uri: &str, body: &[u8]) {
        let (status, answered) = self.s3_send(method, uri, body).await;
        assert!(
            (200..300).contains(&status),
            "case {case:?}: S3 {method} {uri} must succeed, got {status} {answered}"
        );
    }

    /// `GET` of an ABSOLUTE url this emulator announced, dispatched back into it the way a
    /// client that was handed that address would — the host the URL names and nothing of
    /// this fixture's own addressing.
    pub(crate) async fn fetch(&self, url: &str) -> (u16, Vec<u8>) {
        let answered = self.follow("GET", url, &[], Vec::new()).await;
        (answered.status, answered.body)
    }

    /// One request to an ABSOLUTE url this emulator published, exactly as a client holding it
    /// would send it: the URL as signed, carrying no `Authorization` header of its own, plus
    /// `headers` — which is how the headers a published upload target states are sent back.
    pub(crate) async fn follow(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: Vec<u8>,
    ) -> Followed {
        let host = url
            .split_once("://")
            .and_then(|(_, rest)| rest.split('/').next())
            .unwrap_or_default()
            .to_string();
        let mut builder = http::Request::builder()
            .method(method)
            .uri(url)
            .header("host", host);
        for (name, value) in headers {
            builder = builder.header(name, value);
        }
        let request = builder
            .body(Bytes::from(body))
            .expect("a well-formed test request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|value| value.to_str().ok())
                .map(str::to_string)
        };
        let content_type = header("content-type");
        let content_disposition = header("content-disposition");
        let error_code = header("x-amzn-errortype").unwrap_or_default();
        Followed {
            status,
            body: response.into_body().to_vec(),
            content_type,
            content_disposition,
            error_code,
        }
    }

    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// The engine this emulator was built over — the single shared store its handlers
    /// read, so a suite can put a record there the way another service's fixture does
    /// and then read it back over HTTP.
    pub(crate) fn engine(&self) -> &InMemoryEngine {
        &self.engine
    }

    pub(crate) async fn send(&self, method: &str, uri: &str, body: Option<Value>) -> (u16, Value) {
        let answer = self.send_answer(method, uri, body).await;
        (answer.status, answer.body)
    }

    /// The same call as [`Connect::send`], keeping the `x-amzn-errortype` header a
    /// suite needs to tell two modelled errors of the same status apart.
    pub(crate) async fn send_answer(&self, method: &str, uri: &str, body: Option<Value>) -> Answer {
        self.send_answer_with_headers(method, uri, &[], body).await
    }

    /// The same call as [`Connect::send_answer`] with extra request headers, for a suite
    /// that has to put a modelled `@httpHeader` on the wire.
    pub(crate) async fn send_answer_with_headers(
        &self,
        method: &str,
        uri: &str,
        headers: &[(String, String)],
        body: Option<Value>,
    ) -> Answer {
        let payload = body.map_or_else(Bytes::new, |value| {
            Bytes::from(serde_json::to_vec(&value).expect("serialize the request body"))
        });
        let mut builder = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", "connect.amazonaws.com")
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=TESTKEY/20240101/{}/connect/aws4_request, \
                     SignedHeaders=host, Signature=abc",
                    self.region
                ),
            );
        for (name, value) in headers {
            builder = builder.header(name, value);
        }
        let request = builder
            .body(payload)
            .expect("a well-formed test request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Answer {
            status,
            error_code,
            body: parsed,
        }
    }

    /// `CreateInstance`, asserting success and handing back `(Id, Arn)`.
    pub(crate) async fn create_instance(&self, body: Value) -> (String, String) {
        let (status, out) = self.send("PUT", "/instance", Some(body.clone())).await;
        assert_eq!(status, 200, "CreateInstance {body}: got {out}");
        (
            out["Id"].as_str().expect("Id").to_string(),
            out["Arn"].as_str().expect("Arn").to_string(),
        )
    }

    /// The identifier and ARN of the queue a new instance is born with — the queue every
    /// metric report of that instance narrows by and counts its contacts under — read off
    /// `ListQueues` rather than minted here.
    pub(crate) async fn born_queue(&self, instance_id: &str) -> (String, String) {
        let listed = self
            .send_answer("GET", &format!("/queues-summary/{instance_id}"), None)
            .await;
        assert_eq!(
            listed.status, 200,
            "ListQueues: got {} {}",
            listed.status, listed.body
        );
        let summary = &listed.body["QueueSummaryList"][0];
        let member = |key: &str| {
            summary[key]
                .as_str()
                .unwrap_or_else(|| panic!("a new instance holds a queue, got {}", listed.body))
                .to_string()
        };
        (member("Id"), member("Arn"))
    }

    /// `CreatePrompt`: `PUT /prompts/{InstanceId}`.
    pub(crate) async fn create_prompt(&self, instance_id: &str, body: Value) -> Answer {
        self.send_answer("PUT", &format!("/prompts/{instance_id}"), Some(body))
            .await
    }

    /// `GetPromptFile`: `GET /prompts/{InstanceId}/{PromptId}/file`.
    pub(crate) async fn get_prompt_file(&self, instance_id: &str, prompt_id: &str) -> Answer {
        self.send_answer(
            "GET",
            &format!("/prompts/{instance_id}/{prompt_id}/file"),
            None,
        )
        .await
    }

    /// `ListTagsForResource`: `GET /tags/{resourceArn}`.
    pub(crate) async fn list_tags_for_resource(&self, resource_arn: &str) -> Answer {
        self.send_answer("GET", &format!("/tags/{}", label(resource_arn)), None)
            .await
    }

    /// `CreateQueue`, asserting success and handing back the queue's ARN.
    pub(crate) async fn queue_arn(&self, instance_id: &str, body: Value) -> String {
        let created = self
            .send_answer("PUT", &format!("/queues/{instance_id}"), Some(body.clone()))
            .await;
        assert_eq!(
            created.status, 200,
            "CreateQueue {body}: got {} {}",
            created.status, created.body
        );
        created.body["QueueArn"]
            .as_str()
            .unwrap_or_else(|| panic!("CreateQueue answers a QueueArn, got {}", created.body))
            .to_string()
    }

    /// `CreateContactFlow`, asserting success and handing back the flow's ARN.
    pub(crate) async fn contact_flow_arn(&self, instance_id: &str, body: Value) -> String {
        let created = self
            .send_answer(
                "PUT",
                &format!("/contact-flows/{instance_id}"),
                Some(body.clone()),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "CreateContactFlow {body}: got {} {}",
            created.status, created.body
        );
        created.body["ContactFlowArn"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "CreateContactFlow answers a ContactFlowArn, got {}",
                    created.body
                )
            })
            .to_string()
    }

    /// `CreateHoursOfOperation`, asserting success and handing back its ARN.
    pub(crate) async fn hours_of_operation_arn(&self, instance_id: &str, body: Value) -> String {
        let created = self
            .send_answer(
                "PUT",
                &format!("/hours-of-operations/{instance_id}"),
                Some(body.clone()),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "CreateHoursOfOperation {body}: got {} {}",
            created.status, created.body
        );
        created.body["HoursOfOperationArn"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "CreateHoursOfOperation answers a HoursOfOperationArn, got {}",
                    created.body
                )
            })
            .to_string()
    }

    /// `ClaimPhoneNumber` of the first number the inventory advertises for this instance,
    /// handing back the claim's ARN.
    pub(crate) async fn claimed_phone_number_arn(&self, instance_id: &str, tags: Value) -> String {
        let search = self
            .send_answer(
                "POST",
                "/phone-number/search-available",
                Some(json!({
                    "InstanceId": instance_id,
                    "PhoneNumberCountryCode": "US",
                    "PhoneNumberType": "TOLL_FREE",
                })),
            )
            .await;
        assert_eq!(
            search.status, 200,
            "SearchAvailablePhoneNumbers: got {} {}",
            search.status, search.body
        );
        let number = search.body["AvailableNumbersList"][0]["PhoneNumber"]
            .as_str()
            .unwrap_or_else(|| panic!("the search advertises a number, got {}", search.body))
            .to_string();
        let claimed = self
            .send_answer(
                "POST",
                "/phone-number/claim",
                Some(json!({
                    "InstanceId": instance_id,
                    "PhoneNumber": number,
                    "Tags": tags,
                })),
            )
            .await;
        assert_eq!(
            claimed.status, 200,
            "ClaimPhoneNumber {number}: got {} {}",
            claimed.status, claimed.body
        );
        claimed.body["PhoneNumberArn"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "ClaimPhoneNumber answers a PhoneNumberArn, got {}",
                    claimed.body
                )
            })
            .to_string()
    }
}

/// A RIFF/WAVE file of `data`: the `fmt ` chunk states `format_tag`, `channels`,
/// `sample_rate` and `bits`, and the data chunk holds those bytes.
///
/// Laid out here, byte by byte, as the container lays a WAVE file out — so a suite that
/// stages the audio object a prompt is created from states the source's own encoding rather
/// than reading it off anything the emulator writes.
pub(crate) fn wave_file(
    format_tag: u16,
    channels: u16,
    sample_rate: u32,
    bits: u16,
    data: &[u8],
) -> Vec<u8> {
    let block_align = channels * (bits / 8);
    let length = u32::try_from(data.len()).expect("a staged file fits a RIFF length");
    let mut file = Vec::with_capacity(data.len() + 44);
    file.extend_from_slice(b"RIFF");
    file.extend_from_slice(&(36 + length).to_le_bytes());
    file.extend_from_slice(b"WAVE");
    file.extend_from_slice(b"fmt ");
    file.extend_from_slice(&16u32.to_le_bytes());
    file.extend_from_slice(&format_tag.to_le_bytes());
    file.extend_from_slice(&channels.to_le_bytes());
    file.extend_from_slice(&sample_rate.to_le_bytes());
    file.extend_from_slice(&(sample_rate * u32::from(block_align)).to_le_bytes());
    file.extend_from_slice(&block_align.to_le_bytes());
    file.extend_from_slice(&bits.to_le_bytes());
    file.extend_from_slice(b"data");
    file.extend_from_slice(&length.to_le_bytes());
    file.extend_from_slice(data);
    file
}

/// The body of the first chunk of the RIFF/WAVE file `bytes` whose identifier is `id`, or
/// `None` when the bytes are no RIFF/WAVE file or carry no such chunk — the walk a client
/// that was handed an audio file makes over it: an identifier, a length, that many bytes,
/// padded to an even length.
pub(crate) fn wave_chunk<'a>(bytes: &'a [u8], id: &[u8; 4]) -> Option<&'a [u8]> {
    if bytes.get(0..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
        return None;
    }
    let mut offset = 12;
    while let (Some(chunk_id), Some(length)) = (
        bytes.get(offset..offset + 4),
        bytes.get(offset + 4..offset + 8),
    ) {
        let length = u32::from_le_bytes(length.try_into().ok()?) as usize;
        let start = offset + 8;
        if chunk_id == id {
            return bytes.get(start..(start + length).min(bytes.len()));
        }
        offset = start + length + length % 2;
    }
    None
}

/// The `fmt ` chunk of the RIFF/WAVE file `bytes`, as the six fields a reader unpacks from
/// its first sixteen bytes: `(wFormatTag, nChannels, nSamplesPerSec, nAvgBytesPerSec,
/// nBlockAlign, wBitsPerSample)`.
pub(crate) fn wave_format(bytes: &[u8]) -> Option<(u16, u16, u32, u32, u16, u16)> {
    let fmt = wave_chunk(bytes, b"fmt ")?;
    let at_16 = |at: usize| -> Option<u16> {
        Some(u16::from_le_bytes(fmt.get(at..at + 2)?.try_into().ok()?))
    };
    let at_32 = |at: usize| -> Option<u32> {
        Some(u32::from_le_bytes(fmt.get(at..at + 4)?.try_into().ok()?))
    };
    Some((
        at_16(0)?,
        at_16(2)?,
        at_32(4)?,
        at_32(8)?,
        at_16(12)?,
        at_16(14)?,
    ))
}

/// The modelled `TagMap` maximum: `smithy_query(query="shape",shape="TagMap")` -> length
/// min 1 max 50.
pub(crate) const TAG_MAP_MAXIMUM: usize = 50;

/// The sentence this service's `ResourceNotFoundException` carries, written out here
/// rather than read off the implementation so the suites pin the text itself.
pub(crate) const RESOURCE_NOT_FOUND: &str = "Resource not found";

/// An identifier of the form this service mints that names nothing, so a row can build
/// the ARN of a resource that was never stored.
pub(crate) const ABSENT_ID: &str = "11111111-2222-3333-4444-555555555555";

/// A flow content of the documented form: the JSON string of a flow definition.
pub(crate) const FLOW_CONTENT: &str = r#"{"Version":"2019-10-30","StartAction":"a1","Actions":[{"Identifier":"a1","Type":"DisconnectParticipant","Parameters":{}}]}"#;

/// The smallest document the Amazon Connect Flow language admits: the language version, one
/// action, and the `StartAction` naming it. Used where a suite needs a VALID content that is
/// not [`FLOW_CONTENT`].
pub(crate) const SMALLEST_FLOW_CONTENT: &str = r#"{"Version":"2019-10-30","StartAction":"only","Actions":[{"Identifier":"only","Type":"DisconnectParticipant"}]}"#;

/// The checksum Amazon Connect reports for a flow content: the SHA-256 of its bytes, lowercase
/// hex — computed here from the content the test SENT, so no assertion reads the value back out
/// of the handler. One definition for every suite that asserts on `FlowContentSha256`.
pub(crate) fn sha256_hex(content: &str) -> String {
    hex::encode(Sha256::digest(content.as_bytes()))
}

/// An ARN as ONE URI path segment: `/tags/{resourceArn}` binds the ARN to a non-greedy
/// label, so its `:` and `/` travel as `%3A` and `%2F` or the request addresses a
/// different route.
pub(crate) fn label(arn: &str) -> String {
    arn.replace('%', "%25")
        .replace(':', "%3A")
        .replace('/', "%2F")
}

/// A minimal valid `CreateQueue` body carrying `tags`.
pub(crate) fn queue_with_tags(name: &str, tags: Value) -> Value {
    json!({ "Name": name, "HoursOfOperationId": ABSENT_ID, "Tags": tags })
}

/// The `tags` member of an answer, as a plain map, or `None` when the answer carries no
/// `tags` member at all.
pub(crate) fn tags_of(answer: &Answer) -> Option<BTreeMap<String, String>> {
    let tags = answer.body.get("tags")?;
    Some(
        tags.as_object()
            .unwrap_or_else(|| panic!("tags is a map, got {tags}"))
            .iter()
            .map(|(key, value)| {
                (
                    key.clone(),
                    value
                        .as_str()
                        .unwrap_or_else(|| panic!("a tag value is a string, got {value}"))
                        .to_string(),
                )
            })
            .collect(),
    )
}

/// `tags` as the request that stored them sent it.
pub(crate) fn expected(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

/// A tag map of `count` distinct entries, for the size rows.
pub(crate) fn tag_map(count: usize) -> Value {
    Value::Object(
        (0..count)
            .map(|index| (format!("key{index}"), json!(format!("value{index}"))))
            .collect(),
    )
}

/// The map [`tag_map`] builds, as the map a read of a resource carrying it should report.
pub(crate) fn tag_map_want(count: usize) -> BTreeMap<String, String> {
    (0..count)
        .map(|index| (format!("key{index}"), format!("value{index}")))
        .collect()
}

/// The keys [`tag_map`] builds, as the list a request names.
pub(crate) fn tag_map_keys(count: usize) -> Vec<String> {
    (0..count).map(|index| format!("key{index}")).collect()
}

/// Build the `maxResults`/`nextToken` query string the `List*` models bind, plus any
/// number of repetitions of one list-valued query parameter (`queueTypes`,
/// `contactFlowTypes`). Pass an empty `values` for a `List*` that binds no such member.
pub(crate) fn query(
    max_results: Option<i32>,
    token: Option<&str>,
    repeated: &str,
    values: &[&str],
) -> String {
    let mut params: Vec<String> = Vec::new();
    if let Some(max) = max_results {
        params.push(format!("maxResults={max}"));
    }
    if let Some(token) = token {
        params.push(format!("nextToken={token}"));
    }
    for value in values {
        params.push(format!("{repeated}={value}"));
    }
    if params.is_empty() {
        String::new()
    } else {
        format!("?{}", params.join("&"))
    }
}

/// A minimal valid `CreateInstance` body.
pub(crate) fn connect_managed(alias: &str) -> Value {
    json!({
        "IdentityManagementType": "CONNECT_MANAGED",
        "InstanceAlias": alias,
        "InboundCallsEnabled": true,
        "OutboundCallsEnabled": true,
    })
}

/// `8-4-4-4-12` hex: the shape of the identifiers Connect mints. The service itself owns
/// that predicate — its handlers refuse a path label of any other form — so this asks it
/// rather than keeping a second copy of the shape.
pub(crate) fn looks_like_a_uuid(value: &str) -> bool {
    service_com_amazonaws_connect_amazonconnectservice::state::is_resource_id(value)
}

/// 64 lowercase hex digits: the shape of the token Connect mints an instance ASSOCIATION's
/// handle as, a different id family from the UUIDs above. The service owns that predicate
/// beside the minter, so this asks it rather than keeping a second copy of the shape.
pub(crate) fn looks_like_an_association_token(value: &str) -> bool {
    service_com_amazonaws_connect_amazonconnectservice::state::is_association_id(value)
}

/// Pull one member out of every entry of a summary list.
pub(crate) fn ids_of(list: &Value, key: &str) -> Vec<String> {
    list.as_array()
        .expect("a summary list")
        .iter()
        .map(|entry| entry[key].as_str().expect("an id").to_string())
        .collect()
}
