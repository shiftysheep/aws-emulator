// SPDX-License-Identifier: CC0-1.0

//! What the CBOR representation of this service's `awsJson1_1` protocol reads a member FROM:
//! the MAJOR TYPE of the item the body carries at it, judged against the type the model declares
//! for that member.
//!
//! RULE: over this encoding a member is read from the item whose major type carries its modelled
//! type — a blob from a byte string, an instant from the epoch-TAGGED item CBOR carries one in
//! (RFC 8949 section 3.4.2), a string from text — and from no other item, whatever value that
//! item spells. An item the member cannot be read from never becomes a value at all, so it is a
//! SERIALIZATION fault rather than a constraint violation: `400 SerializationException` whose
//! capitalized `Message` states what arrived and what it could not be converted to, answered
//! before the operation runs, so nothing the request carried reaches the stream. A TAG is a
//! marker on the value under it rather than a value of its own: at an instant member the
//! epoch-tagged item is the one form that reads, and anywhere else a tagged item is refused and
//! stated by the scalar the tag wraps.
//!
//! The rows differ along what the rule generalises over: the operation, the member and the type
//! the model declares for it (blob, timestamp, string), the MAJOR TYPE of the item sent (byte
//! string, text, whole number, float, flag, tagged), the tag on it where it carries one, the
//! value itself, and whether the item is definite- or indefinite-length. Every row addresses a
//! stream that EXISTS and is ACTIVE, so the only thing standing between each request and a 200 is
//! the item at the one member.
//!
//! The bodies are written as raw CBOR here rather than through an encoder, because the rule is
//! about forms an encoder does not offer: a chunked byte string, and an item under a tag the
//! member's modelled type is not read from.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_kinesis_kinesis_20131202::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The media type of the CBOR representation of this service's protocol.
const CBOR: &str = "application/x-amz-cbor-1.1";

/// The media type of its JSON representation, which the state assertions read through — one
/// store, read in the other encoding.
const JSON: &str = "application/x-amz-json-1.1";

/// The `X-Amz-Target` prefix of this service (`OPERATIONS.md`, "Wire protocol").
const TARGET_PREFIX: &str = "Kinesis_20131202";

/// The error class a value no member could be read from is refused with.
const SERIALIZATION_EXCEPTION: &str = "SerializationException";

/// How long a case keeps looking for a stream to become `ACTIVE`: far longer than the transition
/// a create arms, so a loaded host never fails a case.
const READY_DEADLINE: Duration = Duration::from_secs(60);

/// How long a case waits between two looks at a stream it is waiting for.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(25);

/// CBOR's semantic tag for an epoch-based date and time, the form this encoding carries an
/// INSTANT in (RFC 8949 section 3.4.2).
const EPOCH_TAG: u64 = 1;

/// Its tag for a date and time written as text (RFC 8949 section 3.4.1) — a tagged item that is
/// not the form this protocol carries an instant in.
const DATE_TIME_TEXT_TAG: u64 = 0;

/// One CBOR item, by the major type that carries it.
#[derive(Debug, Clone)]
enum Item {
    /// A text string.
    Text(String),
    /// A byte string, written with its length.
    Bytes(Vec<u8>),
    /// A byte string written as an indefinite-length run of chunks.
    ChunkedBytes(Vec<Vec<u8>>),
    /// A whole number.
    Whole(i64),
    /// A double-precision number.
    Float(f64),
    /// A boolean.
    Flag(bool),
    /// A tagged item: the tag number, and the item it wraps.
    Tagged(u64, Box<Item>),
}

impl Item {
    fn text(value: &str) -> Self {
        Self::Text(value.to_string())
    }

    /// The epoch-tagged item this encoding carries an instant in, at `secs`.
    fn instant(secs: i64) -> Self {
        Self::Tagged(EPOCH_TAG, Box::new(Self::Whole(secs)))
    }

    /// This item's bytes, appended to `out`.
    fn encode(&self, out: &mut Vec<u8>) {
        match self {
            Self::Text(text) => {
                head(out, 3, text.len() as u64);
                out.extend_from_slice(text.as_bytes());
            }
            Self::Bytes(bytes) => {
                head(out, 2, bytes.len() as u64);
                out.extend_from_slice(bytes);
            }
            Self::ChunkedBytes(chunks) => {
                // The indefinite-length head, its chunks, and the break that ends them.
                out.push(0x5F);
                for chunk in chunks {
                    head(out, 2, chunk.len() as u64);
                    out.extend_from_slice(chunk);
                }
                out.push(0xFF);
            }
            Self::Whole(number) => {
                if *number < 0 {
                    head(out, 1, (-1 - *number) as u64);
                } else {
                    head(out, 0, *number as u64);
                }
            }
            Self::Float(number) => {
                out.push(0xFB);
                out.extend_from_slice(&number.to_be_bytes());
            }
            Self::Flag(flag) => out.push(if *flag { 0xF5 } else { 0xF4 }),
            Self::Tagged(tag, wrapped) => {
                head(out, 6, *tag);
                wrapped.encode(out);
            }
        }
    }
}

/// One CBOR item head: the major type and its argument, in the shortest form that holds it
/// (RFC 8949 section 3).
fn head(out: &mut Vec<u8>, major: u8, argument: u64) {
    let major = major << 5;
    match argument {
        0..=23 => out.push(major | argument as u8),
        24..=0xFF => {
            out.push(major | 24);
            out.push(argument as u8);
        }
        0x100..=0xFFFF => {
            out.push(major | 25);
            out.extend_from_slice(&(argument as u16).to_be_bytes());
        }
        0x1_0000..=0xFFFF_FFFF => {
            out.push(major | 26);
            out.extend_from_slice(&(argument as u32).to_be_bytes());
        }
        _ => {
            out.push(major | 27);
            out.extend_from_slice(&argument.to_be_bytes());
        }
    }
}

/// `members` as the CBOR map a request body carries them in.
fn cbor_body(members: &[(&str, Item)]) -> Vec<u8> {
    let mut body = Vec::new();
    head(&mut body, 5, members.len() as u64);
    for (name, value) in members {
        Item::text(name).encode(&mut body);
        value.encode(&mut body);
    }
    body
}

/// The text members of a CBOR map body, in the body's own order; a member carrying anything else
/// is skipped, so an assertion reads what it needs without the body having to be flat.
///
/// Read with the CBOR implementation the framework's own codec is built on, so what is asserted
/// is what a client decodes.
fn text_members(body: &[u8]) -> Vec<(String, String)> {
    use aws_smithy_cbor::data::Type;
    let mut decoder = aws_smithy_cbor::Decoder::new(body);
    let declared = decoder.map().unwrap_or_else(|error| panic!("a map body: {error}"));
    let mut members = Vec::new();
    loop {
        match declared {
            Some(entries) if members.len() as u64 == entries => break,
            None if matches!(decoder.datatype(), Ok(Type::Break)) => break,
            _ => {}
        }
        let Ok(key) = decoder.string() else { break };
        match decoder.datatype() {
            Ok(Type::String | Type::StringIndef) => {
                let Ok(value) = decoder.string() else { break };
                members.push((key, value));
            }
            Ok(_) => {
                if decoder.skip().is_err() {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    members
}

/// The value one of those members carries, or the empty string when the body carries none there
/// — so an assertion reports what the body held rather than panicking on its absence.
fn text_at(body: &[u8], key: &str) -> String {
    text_members(body)
        .into_iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value)
        .unwrap_or_default()
}

/// A router carrying exactly this service, over one shared engine.
struct Emulator {
    router: MultiServiceRouter,
}

/// One answer a call earns.
struct Answer {
    status: u16,
    content_type: String,
    body: Vec<u8>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The signature itself is not under test here, so requests are unauthenticated.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// Call `operation` with `body` already encoded as `content_type`.
    async fn send(&self, content_type: &str, operation: &str, body: Vec<u8>) -> Answer {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", content_type)
            .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/kinesis/\
                 aws4_request, SignedHeaders=host;x-amz-target, Signature=deadbeef",
            )
            .body(Bytes::from(body))
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        Answer {
            status: response.status().as_u16(),
            content_type: response
                .headers()
                .get("content-type")
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default()
                .to_string(),
            body: response.body().to_vec(),
        }
    }

    /// Call `operation` in the CBOR representation, with `members` as its input.
    async fn cbor(&self, operation: &str, members: &[(&str, Item)]) -> Answer {
        self.send(CBOR, operation, cbor_body(members)).await
    }

    /// Call `operation` in the JSON representation, requiring the success it earns.
    async fn json_ok(&self, case: &str, operation: &str, input: &Value) -> Value {
        let answer = self
            .send(JSON, operation, input.to_string().into_bytes())
            .await;
        assert_eq!(
            answer.status,
            200,
            "case {case}: expected {operation} to answer 200, got {} with {:?}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        serde_json::from_slice(&answer.body).unwrap_or(Value::Null)
    }

    /// A one-shard stream, looked at until the transition the create armed has been made.
    async fn active_stream(&self, case: &str, name: &str) {
        self.json_ok(
            case,
            "CreateStream",
            &json!({"StreamName": name, "ShardCount": 1}),
        )
        .await;
        let deadline = std::time::Instant::now() + READY_DEADLINE;
        loop {
            let summary = self
                .json_ok(case, "DescribeStreamSummary", &json!({"StreamName": name}))
                .await;
            let status = summary
                .get("StreamDescriptionSummary")
                .and_then(|held| held.get("StreamStatus"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            if status == "ACTIVE" {
                return;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "case {case}: expected {name} to reach ACTIVE, it is still {status:?}"
            );
            tokio::time::sleep(LOOK_AGAIN_AFTER).await;
        }
    }

    /// The id of that stream's first shard.
    async fn first_shard(&self, case: &str, name: &str) -> String {
        let listed = self
            .json_ok(case, "ListShards", &json!({"StreamName": name}))
            .await;
        listed
            .get("Shards")
            .and_then(|shards| shards.get(0))
            .and_then(|shard| shard.get("ShardId"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| panic!("case {case}: ListShards reported no shard: {listed:?}"))
    }
}

/// What the rule says a row earns.
#[derive(Debug, Clone, Copy)]
enum Expected {
    /// The item carries the member's modelled type: the call is served.
    Served,
    /// It does not: the serialization refusal, carrying this sentence.
    Refused(&'static str),
}

/// One row: an item at one member of one operation.
struct Row {
    case: &'static str,
    operation: &'static str,
    member: &'static str,
    item: Item,
    expected: Expected,
}

/// The whole request for `row`: the item under test at its member, and every other member naming
/// something the operation serves.
fn request(row: &Row, stream: &str, shard: &str) -> Vec<(&'static str, Item)> {
    let mut members: Vec<(&'static str, Item)> = match row.operation {
        "PutRecord" => vec![
            ("StreamName", Item::text(stream)),
            ("PartitionKey", Item::text("pk-1")),
        ],
        "GetShardIterator" => vec![
            ("StreamName", Item::text(stream)),
            ("ShardId", Item::text(shard)),
            ("ShardIteratorType", Item::text("AT_TIMESTAMP")),
        ],
        "DescribeStreamSummary" => Vec::new(),
        other => panic!("no request is written for {other}"),
    };
    members.retain(|(name, _)| *name != row.member);
    members.push((row.member, row.item.clone()));
    members
}

/// The epoch second the instant rows carry, inside and outside a tag alike.
const AN_EPOCH_SECOND: i64 = 1_797_481_958;

/// The text of a date and time, carried where a row sends text at an instant member.
const A_DATE_AND_TIME: &str = "2026-12-17T04:43:47Z";

/// RULE: see the module docs. Every row is one item at one member; the two outcomes are the
/// served call and the serialization refusal, and no row earns a constraint refusal.
#[tokio::test]
async fn the_major_type_of_the_item_decides_whether_a_member_reads() {
    let emulator = Emulator::new();
    let case = "an item at a member of a servable call";
    let stream = "cbor-major-types";
    emulator.active_stream(case, stream).await;
    let shard = emulator.first_shard(case, stream).await;

    // The bytes the byte-string rows write, in the order they write them: the records the stream
    // holds at the end are exactly these ([`a served write is the only one the stream holds`]).
    let written: Vec<Vec<u8>> = vec![
        vec![0x9E, 0x8B, 0x5B, 0xCA, 0xD7, 0xAC],
        vec![0x01, 0x02, 0x03, 0x04, 0x05],
        Vec::new(),
    ];

    let rows: Vec<Row> = vec![
        // A BLOB member: `PutRecord.Data` targets the blob shape `Data`
        // (`smithy_query(query="operation",operation="PutRecord")`, @length 0..10485760).
        Row {
            case: "a byte string at a blob member",
            operation: "PutRecord",
            member: "Data",
            item: Item::Bytes(written[0].clone()),
            expected: Expected::Served,
        },
        Row {
            case: "a chunked byte string at a blob member",
            operation: "PutRecord",
            member: "Data",
            item: Item::ChunkedBytes(vec![vec![0x01, 0x02, 0x03], vec![0x04, 0x05]]),
            expected: Expected::Served,
        },
        Row {
            case: "an empty byte string at a blob member, the modelled lower bound",
            operation: "PutRecord",
            member: "Data",
            item: Item::Bytes(Vec::new()),
            expected: Expected::Served,
        },
        Row {
            case: "text at a blob member",
            operation: "PutRecord",
            member: "Data",
            item: Item::text("notbytes"),
            expected: Expected::Refused("'notbytes' can not be converted to a ByteBuffer"),
        },
        Row {
            case: "other text at the same member: the value is the variable half",
            operation: "PutRecord",
            member: "Data",
            item: Item::text("still not bytes"),
            expected: Expected::Refused("'still not bytes' can not be converted to a ByteBuffer"),
        },
        Row {
            case: "a whole number at a blob member",
            operation: "PutRecord",
            member: "Data",
            item: Item::Whole(5),
            expected: Expected::Refused("'5' can not be converted to a ByteBuffer"),
        },
        Row {
            case: "an epoch-tagged number at a blob member",
            operation: "PutRecord",
            member: "Data",
            item: Item::instant(AN_EPOCH_SECOND),
            expected: Expected::Refused("'1797481958' can not be converted to a ByteBuffer"),
        },
        Row {
            case: "a date-time-tagged text at a blob member",
            operation: "PutRecord",
            member: "Data",
            item: Item::Tagged(DATE_TIME_TEXT_TAG, Box::new(Item::text(A_DATE_AND_TIME))),
            expected: Expected::Refused(
                "'2026-12-17T04:43:47Z' can not be converted to a ByteBuffer",
            ),
        },
        // An INSTANT member: `GetShardIterator.Timestamp` targets the timestamp shape `Timestamp`
        // (`smithy_query(query="operation",operation="GetShardIterator")`).
        Row {
            case: "an epoch-tagged whole number at an instant member",
            operation: "GetShardIterator",
            member: "Timestamp",
            item: Item::instant(AN_EPOCH_SECOND),
            expected: Expected::Served,
        },
        Row {
            case: "an epoch-tagged float at an instant member",
            operation: "GetShardIterator",
            member: "Timestamp",
            item: Item::Tagged(EPOCH_TAG, Box::new(Item::Float(1_797_481_958.25))),
            expected: Expected::Served,
        },
        Row {
            case: "a bare whole number at an instant member",
            operation: "GetShardIterator",
            member: "Timestamp",
            item: Item::Whole(AN_EPOCH_SECOND),
            expected: Expected::Refused("class java.lang.Long can not be converted to a Timestamp"),
        },
        Row {
            case: "another bare whole number: the CLASS is the variable half, not the value",
            operation: "GetShardIterator",
            member: "Timestamp",
            item: Item::Whole(0),
            expected: Expected::Refused("class java.lang.Long can not be converted to a Timestamp"),
        },
        Row {
            case: "text at an instant member",
            operation: "GetShardIterator",
            member: "Timestamp",
            item: Item::text(A_DATE_AND_TIME),
            expected: Expected::Refused(
                "class java.lang.String can not be converted to a Timestamp",
            ),
        },
        Row {
            case: "a flag at an instant member",
            operation: "GetShardIterator",
            member: "Timestamp",
            item: Item::Flag(true),
            expected: Expected::Refused(
                "class java.lang.Boolean can not be converted to a Timestamp",
            ),
        },
        Row {
            case: "a date-time-tagged text at an instant member",
            operation: "GetShardIterator",
            member: "Timestamp",
            item: Item::Tagged(DATE_TIME_TEXT_TAG, Box::new(Item::text(A_DATE_AND_TIME))),
            expected: Expected::Refused(
                "class java.lang.String can not be converted to a Timestamp",
            ),
        },
        Row {
            case: "the epoch tag wrapping text at an instant member",
            operation: "GetShardIterator",
            member: "Timestamp",
            item: Item::Tagged(EPOCH_TAG, Box::new(Item::text(A_DATE_AND_TIME))),
            expected: Expected::Refused(
                "class java.lang.String can not be converted to a Timestamp",
            ),
        },
        // A STRING member: `DescribeStreamSummary.StreamName` targets `StreamName`
        // (`smithy_query(query="operation",operation="DescribeStreamSummary")`).
        Row {
            case: "text at a string member",
            operation: "DescribeStreamSummary",
            member: "StreamName",
            item: Item::text(stream),
            expected: Expected::Served,
        },
        Row {
            case: "a whole number at a string member",
            operation: "DescribeStreamSummary",
            member: "StreamName",
            item: Item::Whole(12),
            expected: Expected::Refused("'12' can not be converted to a CharSequence"),
        },
        Row {
            case: "an epoch-tagged number at a string member",
            operation: "DescribeStreamSummary",
            member: "StreamName",
            item: Item::instant(AN_EPOCH_SECOND),
            expected: Expected::Refused("'1797481958' can not be converted to a CharSequence"),
        },
        Row {
            case: "a date-time-tagged text at a string member",
            operation: "DescribeStreamSummary",
            member: "StreamName",
            item: Item::Tagged(DATE_TIME_TEXT_TAG, Box::new(Item::text(A_DATE_AND_TIME))),
            expected: Expected::Refused(
                "'2026-12-17T04:43:47Z' can not be converted to a CharSequence",
            ),
        },
    ];

    for row in &rows {
        let answer = emulator
            .cbor(row.operation, &request(row, stream, &shard))
            .await;
        assert_eq!(
            answer.content_type, CBOR,
            "case {}: expected the answer in the encoding asked for, got {:?}",
            row.case, answer.content_type
        );
        match row.expected {
            Expected::Served => assert_eq!(
                answer.status,
                200,
                "case {}: expected the call to be served, got {} with {:?}",
                row.case,
                answer.status,
                text_members(&answer.body)
            ),
            Expected::Refused(message) => {
                assert_eq!(
                    answer.status,
                    400,
                    "case {}: expected the serialization refusal, got {} with {:?}",
                    row.case,
                    answer.status,
                    text_members(&answer.body)
                );
                assert_eq!(
                    text_at(&answer.body, "__type"),
                    SERIALIZATION_EXCEPTION,
                    "case {}: expected the serialization class rather than a constraint one, got \
                     {:?}",
                    row.case,
                    text_members(&answer.body)
                );
                assert_eq!(
                    text_at(&answer.body, "Message"),
                    message,
                    "case {}: expected the capitalized Message to state what arrived and what it \
                     could not become, got {:?}",
                    row.case,
                    text_members(&answer.body)
                );
            }
        }
    }

    // The served reads minted an iterator, and the served writes — and only those — reached the
    // stream: the shard holds one record per byte string sent, in the order they were sent, each
    // carrying exactly the bytes that byte string spelled.
    let iterator = emulator
        .json_ok(
            case,
            "GetShardIterator",
            &json!({"StreamName": stream, "ShardId": shard, "ShardIteratorType": "TRIM_HORIZON"}),
        )
        .await
        .get("ShardIterator")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| panic!("case {case}: the read carries an iterator"));
    let read = emulator
        .json_ok(case, "GetRecords", &json!({"ShardIterator": iterator}))
        .await;
    let stored: Vec<String> = read
        .get("Records")
        .and_then(Value::as_array)
        .map(|records| {
            records
                .iter()
                .map(|record| {
                    record
                        .get("Data")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default();
    let expected: Vec<String> = written
        .iter()
        .map(aws_smithy_types::base64::encode)
        .collect();
    assert_eq!(
        stored, expected,
        "case {case}: expected the stream to hold exactly the records the served writes carried, \
         got {stored:?}"
    );
}
