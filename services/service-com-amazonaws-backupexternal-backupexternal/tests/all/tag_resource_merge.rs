// SPDX-License-Identifier: CC0-1.0

//! `TagResource` and `UntagResource` over the wire: the tags a call ADDS to a resource, the
//! ones a call REMOVES from it, and what each refuses.
//!
//! Every case builds the production `MultiServiceRouter`, mounts this service on one shared
//! engine and dispatches real `restJson1` requests — the same path a socket-served SDK
//! request takes — so what is pinned is the HTTP behaviour, not a handler called directly.
//!
//! The rules under test, each asserted over a SET of inputs rather than one request:
//!
//! * `TagResource` MERGES the tags it carries into the set the addressed resource holds — a
//!   key the request names takes the request's value, every stored key it does not name
//!   keeps its own — and PERSISTS it, so a later read of that resource reports exactly that
//!   set, whatever the request carried;
//! * `UntagResource` REMOVES every key it names and leaves every other stored key alone, and
//!   a key the resource does not hold is nothing to remove;
//! * the operation is `@idempotent`, so a repeat of one request leaves the same set behind;
//! * a `ResourceArn` this emulator holds no resource for is REFUSED (404
//!   `ResourceNotFoundException`) with the SAME sentence the resource's own tag listing is
//!   refused with, never answered with a hollow 200 — for every kind of resource
//!   `TaggableResourceArn` admits;
//! * a resource that is on its way out, or already gone, holds no tags a caller can change:
//!   the call conflicts with the state it stands in (409 `ConflictException`);
//! * a resource's whole tag set stays inside the per-resource user-tag quota, so a merge
//!   that would leave it holding more tags than that quota admits is refused (400
//!   `ValidationException`) and stores NOTHING of it;
//! * a removal request outside one of the bounds its key list publishes is refused WHOLE, so
//!   the resource keeps every tag it held — including the keys that request named which were
//!   inside every bound — and one inside all of them removes exactly the keys it names.
//!
//! What a resource HOLDS is read back through both operations that report it — the tagging
//! surface's own `ListTags` and the resource's `GetAppliance` — so a set this suite asserts
//! is a set every reader agrees on. `tests/all/resource_tags.rs` owns the listing's own
//! rules, including the sentence each kind of absent resource is refused with.
//!
//! Nothing here waits: the emulator's clock is STOPPED by the harness, and a case that has
//! to cross a transition's span advances it.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Map, Value};
use service_com_amazonaws_backupexternal_backupexternal::state;
use service_com_amazonaws_backupexternal_backupexternal::{
    ComAmazonawsBackupexternalBackupexternalState as ApplianceStore, EmulatedService,
};
use smithy_server_runtime::MultiServiceRouter;

/// The Region the caller's SigV4 credential scope names. Deliberately not the Region a
/// request carrying no scope at all would fall back to, so a case cannot pass by accident.
const REGION: &str = "ap-southeast-2";

/// An IAM role ARN inside `RoleArn`'s modelled pattern
/// (`^arn:aws[a-z0-9-]{0,30}:iam::[0-9]{12}:role/[a-zA-Z0-9+=,.@_/-]+$`).
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/BackupExternalRole";

/// A resource's tags, keyed by tag key — a key identifies at most one tag.
type TagSet = BTreeMap<String, String>;

/// One row of the merge table: what it is called, the calls that build the set, and the set
/// every later read must report.
type MergeRow = (&'static str, Vec<TagSet>, TagSet);

/// A backup-external emulator and the one wire path into it.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These cases exercise the modelled behaviour, not signature verification.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        // Every case decides its own time: with the clock stopped, no transition falls due
        // until a case advances it, so a status asserted here cannot depend on how fast the
        // host ran the case before it.
        ::service_common::clock::stop(&*engine).expect("the in-memory engine holds a clock");
        Self { router, engine }
    }

    /// Move this emulator's clock on past a transition's span, which is how a case crosses
    /// one without waiting for it.
    fn settle(&self) {
        ::service_common::clock::advance(
            &*self.engine,
            state::TRANSITION_SPAN + Duration::from_secs(1),
        )
        .expect("the in-memory engine holds a clock");
    }

    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> Answer {
        let payload = body
            .map(|value| serde_json::to_vec(&value).expect("a serializable request body"))
            .unwrap_or_default();
        let request = ::http::Request::builder()
            .method(method)
            .uri(format!(
                "https://backup-external.{REGION}.amazonaws.com{path}"
            ))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEXAMPLE/20260112/{REGION}/backup-external/aws4_request, \
                     SignedHeaders=host, Signature=deadbeef"
                ),
            )
            .header("content-type", "application/json")
            .body(::bytes::Bytes::from(payload))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let raw = response.body().clone();
        let document = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or_else(|error| {
                panic!(
                    "{method} {path} answered {status} with a body that is not JSON \
                     ({error}): {:?}",
                    String::from_utf8_lossy(&raw)
                )
            })
        };
        Answer {
            status,
            error_type,
            document,
        }
    }

    /// Create an appliance that must be accepted, answering its `ApplianceArn`.
    async fn create_appliance(&self, name: &str) -> String {
        let answer = self
            .call(
                "POST",
                "/appliances/appliance",
                Some(json!({
                    "ApplianceName": name,
                    "EnvironmentType": "EC2",
                    "ApplianceIamRoleArn": ROLE_ARN,
                    "NodeFaultTolerance": 1,
                    "NetworkConfiguration": {
                        "SubnetGateway": "10.0.0.1",
                        "SubnetMask": "255.255.255.0",
                        "DnsServers": ["10.0.0.2"],
                        "NtpServers": ["10.0.0.3"],
                    },
                })),
            )
            .await;
        answer.expect_status(name, 201);
        answer.text(name, "ApplianceArn")
    }

    /// `TagResource`: `POST /tags/{ResourceArn}/add` with the tags as the request's `Tags`.
    async fn tag(&self, resource_arn: &str, tags: &TagSet) -> Answer {
        let mut carried = Map::new();
        for (key, value) in tags {
            carried.insert(key.clone(), Value::from(value.as_str()));
        }
        self.call(
            "POST",
            &format!("/tags/{}/add", encoded(resource_arn)),
            Some(json!({ "Tags": Value::Object(carried) })),
        )
        .await
    }

    /// Tag a resource with a call that must be accepted.
    async fn tag_ok(&self, case: &str, resource_arn: &str, tags: &TagSet) {
        let answer = self.tag(resource_arn, tags).await;
        answer.expect_status(case, 200);
    }

    /// `UntagResource`: `POST /tags/{ResourceArn}/remove` with the keys as `TagKeys`.
    async fn untag(&self, resource_arn: &str, keys: &[&str]) -> Answer {
        self.call(
            "POST",
            &format!("/tags/{}/remove", encoded(resource_arn)),
            Some(json!({ "TagKeys": keys })),
        )
        .await
    }

    /// `ListTags`, the tagging surface's own reader (`GET /tags/{ResourceArn}`).
    async fn list_tags(&self, resource_arn: &str) -> Answer {
        self.call("GET", &format!("/tags/{}", encoded(resource_arn)), None)
            .await
    }

    async fn get_appliance(&self, appliance_arn: &str) -> Answer {
        self.call(
            "GET",
            &format!("/appliances/appliance/{}", encoded(appliance_arn)),
            None,
        )
        .await
    }

    /// The tag set a resource HOLDS, as both operations that report it answer: the tagging
    /// surface's own listing and the resource's own read
    /// (`GetApplianceOutput$Tags`, "The tags associated with the resource"). They answer out
    /// of one stored record, so a case that found them disagreeing has found a defect.
    async fn tags_held(&self, case: &str, appliance_arn: &str) -> TagSet {
        let listed = self.list_tags(appliance_arn).await;
        listed.expect_status(case, 200);
        let reported = self.get_appliance(appliance_arn).await;
        reported.expect_status(case, 200);
        let by_listing = listed.tag_map(case, "Tags");
        let by_read = reported.tag_map(case, "Tags");
        assert_eq!(
            by_listing, by_read,
            "case {case:?}: ListTags and GetAppliance must report one stored set"
        );
        by_listing
    }

    /// Record one node on the stored appliance, as a node that came up on it.
    ///
    /// A node registers itself out of band — no operation of this model registers one — so a
    /// case that needs an appliance whose deletion WAITS for a node to confirm it records that
    /// node in the store directly, the way the sibling suites arrange a state no operation
    /// reaches.
    fn register_node(&self, appliance_arn: &str) {
        let store = self.engine.state::<ApplianceStore>();
        let mut held = store.lock();
        let appliance = held
            .appliances
            .get_mut(appliance_arn)
            .unwrap_or_else(|| panic!("the store holds the appliance {appliance_arn}"));
        appliance.nodes.push(state::ApplianceNode::registered(
            state::node_arn(REGION, "00000000-0000-0000-0000-000000000000"),
            "10.0.1.0".to_string(),
            Some("1.2.3".to_string()),
            SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000),
        ));
    }

    async fn delete_appliance(&self, case: &str, appliance_arn: &str) {
        let answer = self
            .call(
                "DELETE",
                &format!("/appliances/appliance/{}", encoded(appliance_arn)),
                None,
            )
            .await;
        answer.expect_status(case, 200);
    }

    /// The management status the store holds for `appliance_arn`, as of the emulator's own
    /// clock.
    fn held_status(&self, appliance_arn: &str) -> String {
        let store = self.engine.state::<ApplianceStore>();
        let mut held = store.lock();
        let now = ::service_common::clock::now(&*self.engine);
        let appliance = held
            .appliances
            .get_mut(appliance_arn)
            .unwrap_or_else(|| panic!("the store holds the appliance {appliance_arn}"));
        appliance.settle(now);
        appliance.management_status.clone()
    }
}

/// One answer from the wire: its status, the error shape `restJson1` names in
/// `x-amzn-errortype`, and its JSON document.
struct Answer {
    status: u16,
    error_type: String,
    document: Value,
}

impl Answer {
    fn expect_status(&self, case: &str, expected: u16) {
        assert_eq!(
            self.status, expected,
            "case {case:?}: expected HTTP {expected}, got {} ({})",
            self.status, self.document
        );
    }

    /// The error CLASS this answer names: the shape `x-amzn-errortype` carries — the header
    /// `restJson1` resolves an error shape from — falling back to the `__type` the error
    /// envelope carries in the document, with any namespace prefix dropped.
    fn error_code(&self) -> String {
        let raw = if self.error_type.is_empty() {
            self.document["__type"].as_str().unwrap_or_default()
        } else {
            self.error_type.as_str()
        };
        raw.rsplit(['#', '/', ':'])
            .next()
            .unwrap_or(raw)
            .to_string()
    }

    /// The error message this answer carries, under either casing the protocols render the
    /// member with.
    fn message(&self) -> String {
        for key in ["Message", "message"] {
            if let Some(text) = self.document[key].as_str() {
                return text.to_string();
            }
        }
        String::new()
    }

    fn text(&self, case: &str, member: &str) -> String {
        self.document[member]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a {member} in the answer, got {}",
                    self.document
                )
            })
            .to_string()
    }

    /// The `member` of this answer read as a tag map; an absent member is NO tags, which is
    /// how an optional `AwsTagMap` reports an untagged resource.
    fn tag_map(&self, case: &str, member: &str) -> TagSet {
        let empty = Map::new();
        let held = match &self.document[member] {
            Value::Null => &empty,
            Value::Object(object) => object,
            other => panic!("case {case:?}: expected {member} to be a map, got {other}"),
        };
        held.iter()
            .map(|(key, value)| {
                let text = value.as_str().unwrap_or_else(|| {
                    panic!("case {case:?}: expected a text tag value for {key:?}, got {value}")
                });
                (key.clone(), text.to_string())
            })
            .collect()
    }
}

/// Percent-encode the reserved characters a `TaggableResourceArn` carries so the whole ARN
/// fits the single URI label the tagging operations bind it to: `:` and `/` are path
/// delimiters (RFC 3986 section 2.2), and the label is not greedy, so an SDK encodes both.
fn encoded(resource_arn: &str) -> String {
    resource_arn
        .replace('%', "%25")
        .replace(':', "%3A")
        .replace('/', "%2F")
}

/// The 36-character identifier an appliance's ARN ends with, as `ApplianceArn`'s modelled
/// pattern publishes it (`:appliance:[a-zA-Z0-9-]{36}$`) — what a refusal names the
/// appliance by.
fn appliance_id(appliance_arn: &str) -> String {
    appliance_arn
        .rsplit_once(':')
        .map(|(_, id)| id.to_string())
        .unwrap_or_else(|| appliance_arn.to_string())
}

/// A tag map from pairs, so a case states its tags inline.
fn tags(pairs: &[(&str, &str)]) -> TagSet {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

/// `count` tags of distinct keys, which is how a case reaches the ceiling a resource's tag
/// set is bounded by.
fn bulk_tags(prefix: &str, count: usize) -> TagSet {
    (0..count)
        .map(|index| (format!("{prefix}{index}"), format!("value-{index}")))
        .collect()
}

#[tokio::test]
async fn tagging_merges_into_the_stored_set_and_every_read_reports_it() {
    let emulator = Emulator::new();

    // The rows span what the rule generalises over: how many calls build the set, how many
    // tags one call carries, whether a key is fresh or already held, and which characters
    // and lengths `TagKey` and `TagValue` admit — a key at the published maximum of 128
    // characters, a value at its own maximum of 256, the empty value `TagValue`'s minimum of
    // 0 admits, and keys spanning the character class both publish
    // (`^[\p{L}\p{Z}\p{N}_.:/=+\-@]*$`, from
    // `smithy_query(query="shape",shape="TagKey,TagValue")`).
    let longest_key = "k".repeat(128);
    let longest_value = "v".repeat(256);
    let rows: Vec<MergeRow> = vec![
        (
            "one tag",
            vec![tags(&[("Env", "prod")])],
            tags(&[("Env", "prod")]),
        ),
        (
            "a second call adds to what the first left",
            vec![tags(&[("Env", "prod")]), tags(&[("Team", "backup")])],
            tags(&[("Env", "prod"), ("Team", "backup")]),
        ),
        (
            "a key already held takes the later value and the others keep theirs",
            vec![
                tags(&[("Env", "prod"), ("Team", "backup")]),
                tags(&[("Env", "staging")]),
            ],
            tags(&[("Env", "staging"), ("Team", "backup")]),
        ),
        (
            "one call carrying several tags",
            vec![tags(&[("a", "1"), ("b", "2"), ("c", "3")])],
            tags(&[("a", "1"), ("b", "2"), ("c", "3")]),
        ),
        (
            "a repeat of one request leaves the same set",
            vec![tags(&[("Env", "prod")]), tags(&[("Env", "prod")])],
            tags(&[("Env", "prod")]),
        ),
        (
            "a key at the published maximum length, with the empty value",
            vec![tags(&[(longest_key.as_str(), "")])],
            tags(&[(longest_key.as_str(), "")]),
        ),
        (
            "a value at the published maximum length",
            vec![tags(&[("Report", longest_value.as_str())])],
            tags(&[("Report", longest_value.as_str())]),
        ),
        (
            "keys and values spanning the published character class",
            vec![tags(&[
                ("cost centre", "finance team"),
                ("Ключ", "значение"),
                ("tier.2", "a:b/c=d+e-f@g_h"),
                ("42", "7"),
            ])],
            tags(&[
                ("cost centre", "finance team"),
                ("Ключ", "значение"),
                ("tier.2", "a:b/c=d+e-f@g_h"),
                ("42", "7"),
            ]),
        ),
        (
            "a call carrying as many tags as the per-resource quota admits",
            vec![bulk_tags("bulk-", state::MAX_USER_TAGS)],
            bulk_tags("bulk-", state::MAX_USER_TAGS),
        ),
    ];

    for (case, calls, expected) in rows {
        // Each row gets its own appliance, so one row's tags are never another's.
        let arn = emulator.create_appliance(case).await;
        // An appliance created with no tags holds none before one is added.
        let before = emulator.tags_held(case, &arn).await;
        assert!(
            before.is_empty(),
            "case {case:?}: expected no tags before the first call, got {before:?}"
        );

        for carried in &calls {
            emulator.tag_ok(case, &arn, carried).await;
        }

        let reported = emulator.tags_held(case, &arn).await;
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the merged set {expected:?}, got {reported:?}"
        );

        // The set is PERSISTED, so a read after the clock has moved on reports it too.
        emulator.settle();
        let later = emulator.tags_held(case, &arn).await;
        assert_eq!(
            later, expected,
            "case {case:?}: expected the stored set {expected:?} on a later read, got \
             {later:?}"
        );
    }
}

#[tokio::test]
async fn an_arn_naming_no_resource_this_emulator_holds_is_refused() {
    let emulator = Emulator::new();
    let held = emulator.create_appliance("held").await;
    emulator.settle();
    emulator
        .tag_ok("held", &held, &tags(&[("Env", "prod")]))
        .await;

    // Every row is inside `TaggableResourceArn`'s modelled pattern
    // (`^arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:[a-zA-Z0-9-]{1,32}[:/][a-zA-Z0-9_.:/-]{1,128}$`)
    // and names no resource this emulator holds: an appliance nothing minted, the held
    // appliance as another Region names it (a resource belongs to the Region its create was
    // signed for), and the other kinds of resource that pattern admits, for which this
    // service mints nothing at all.
    let account = ::engine::emulator_account_id();
    let elsewhere = held.replace(REGION, "eu-central-1");
    let rows = vec![
        (
            "an appliance ARN nothing minted",
            format!(
                "arn:aws:backup-external:{REGION}:{account}:appliance:\
                 00000000-0000-4000-8000-000000000000"
            ),
        ),
        ("the held appliance in another Region", elsewhere),
        (
            "an appliance node ARN",
            format!("arn:aws:backup-external:{REGION}:{account}:appliance-node:node-1"),
        ),
        (
            "a resource provider ARN written with a slash",
            format!("arn:aws:backup-external:{REGION}:{account}:resource-provider/provider-1"),
        ),
        (
            "a resource target ARN",
            format!("arn:aws:backup-external:{REGION}:{account}:resource-target:target-1"),
        ),
    ];

    for (case, resource_arn) in rows {
        let answer = emulator.tag(&resource_arn, &tags(&[("Env", "dev")])).await;
        answer.expect_status(case, 404);
        assert_eq!(
            answer.error_code(),
            "ResourceNotFoundException",
            "case {case:?}: got {}",
            answer.document
        );

        // One ARN naming no resource has ONE refusal across the whole tag plane: the
        // sentence a tagging call is refused with is the sentence the same ARN's untagging
        // call and its tag listing are refused with, and it is the tag plane's own FIXED
        // text, naming neither the kind of resource nor the identifier the ARN carries.
        let untagged = emulator.untag(&resource_arn, &["Env"]).await;
        untagged.expect_status(case, 404);
        let listed = emulator.list_tags(&resource_arn).await;
        listed.expect_status(case, 404);
        let refusal = answer.message();
        assert_eq!(
            refusal, "Resource not found.",
            "case {case:?}: expected the tag plane's own sentence, got {refusal:?}"
        );
        for (operation, other) in [("UntagResource", &untagged), ("ListTags", &listed)] {
            assert_eq!(
                other.message(),
                refusal,
                "case {case:?}: {operation} must refuse one absent resource identically, got \
                 {:?}",
                other.message()
            );
        }
    }

    // Nothing was stored anywhere: the resource this emulator DOES hold still carries only
    // the tag it was given.
    let reported = emulator.tags_held("held", &held).await;
    assert_eq!(
        reported,
        tags(&[("Env", "prod")]),
        "a refused call must store nothing, got {reported:?}"
    );
}

#[tokio::test]
async fn a_resource_on_its_way_out_cannot_be_tagged() {
    let emulator = Emulator::new();

    // Both statuses a deletion puts an appliance through: the wait for it to confirm the
    // deletion, and the deletion itself.
    for (case, cross_the_span, expected_status) in [
        ("a deleting resource", false, state::STATUS_DELETING),
        ("a deleted resource", true, state::STATUS_DELETED),
    ] {
        let arn = emulator.create_appliance(case).await;
        emulator.settle();
        emulator.tag_ok(case, &arn, &tags(&[("Env", "prod")])).await;
        // A node came up on this appliance, so its deletion waits for that node to confirm
        // it: that wait is the `DELETING` stage, and `DELETED` is reached once the clock owes
        // it.
        emulator.register_node(&arn);
        emulator.delete_appliance(case, &arn).await;
        if cross_the_span {
            emulator.settle();
        }
        assert_eq!(
            emulator.held_status(&arn),
            expected_status,
            "case {case:?}: the case must drive the appliance into {expected_status}"
        );

        let answer = emulator.tag(&arn, &tags(&[("Env", "staging")])).await;
        answer.expect_status(case, 409);
        assert_eq!(
            answer.error_code(),
            "ConflictException",
            "case {case:?}: got {}",
            answer.document
        );
        // The refusal states the appliance's own identifier and the status it stands in,
        // which is what tells a caller a retry cannot help. The whole ARN is NOT what names
        // the appliance in it.
        let message = answer.message();
        for named in [appliance_id(&arn).as_str(), expected_status] {
            assert!(
                message.contains(named),
                "case {case:?}: expected the refusal to state {named:?}, got {message:?}"
            );
        }

        // And the set it held is untouched.
        let reported = emulator.tags_held(case, &arn).await;
        assert_eq!(
            reported,
            tags(&[("Env", "prod")]),
            "case {case:?}: a refused call must change no tag, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn a_merge_past_the_tag_ceiling_is_refused_and_stores_nothing() {
    let emulator = Emulator::new();
    let arn = emulator.create_appliance("at the ceiling").await;
    emulator.settle();

    // Fill the resource to the ceiling its tag set is bounded by: the per-resource user-tag
    // quota, which is stricter than the `@length(max: 200)` the map a request carries is
    // bounded by.
    let ceiling = state::MAX_USER_TAGS;
    let held = bulk_tags("tag-", ceiling);
    emulator.tag_ok("filling the set", &arn, &held).await;
    let reported = emulator.tags_held("filling the set", &arn).await;
    assert_eq!(
        reported.len(),
        ceiling,
        "expected the set to hold {ceiling} tags, got {}",
        reported.len()
    );

    // A call that would leave the resource holding one more tag than that is refused — and
    // NOTHING of it is stored, not even the key that was already held and would have fitted.
    let mut past_the_ceiling = tags(&[("tag-0", "rewritten"), ("one-too-many", "x")]);
    let answer = emulator.tag(&arn, &past_the_ceiling).await;
    answer.expect_status("one fresh key past the ceiling", 400);
    assert_eq!(
        answer.error_code(),
        "ValidationException",
        "case \"one fresh key past the ceiling\": got {}",
        answer.document
    );
    let expected = format!("The resultant tag set must not have more than {ceiling} user tags.");
    assert_eq!(
        answer.message(),
        expected,
        "expected {expected:?}, got {:?}",
        answer.message()
    );
    let after_refusal = emulator
        .tags_held("one fresh key past the ceiling", &arn)
        .await;
    assert_eq!(
        after_refusal, held,
        "a refused merge must store nothing: expected the set unchanged, got a difference"
    );

    // A call that adds no key is still admitted at the ceiling: it updates what is there
    // rather than asking the resource to hold more.
    past_the_ceiling.remove("one-too-many");
    emulator
        .tag_ok("rewriting a held key at the ceiling", &arn, &past_the_ceiling)
        .await;
    let mut expected = held.clone();
    expected.insert("tag-0".to_string(), "rewritten".to_string());
    let after_update = emulator
        .tags_held("rewriting a held key at the ceiling", &arn)
        .await;
    assert_eq!(
        after_update, expected,
        "expected the held key to take the new value and the set to stay at the ceiling"
    );
}

#[tokio::test]
async fn untag_resource_removes_the_keys_it_names_and_leaves_the_rest() {
    // RULE: a call removes exactly the keys it names and nothing else, and a key the
    // resource does not hold is nothing to remove. The rows differ along what that
    // generalises over: how many keys are named, how many of them the resource holds, and
    // whether the whole set or none of it goes.
    let held = tags(&[
        ("Application", "backup"),
        ("CostCentre", "4711"),
        ("Environment", "staging"),
        ("Owner", "platform"),
    ]);
    // (case, the keys the call names, the keys left behind).
    let rows: Vec<(&str, Vec<&str>, Vec<&str>)> = vec![
        (
            "one held key",
            vec!["Owner"],
            vec!["Application", "CostCentre", "Environment"],
        ),
        (
            "several held keys at once",
            vec!["Owner", "CostCentre"],
            vec!["Application", "Environment"],
        ),
        (
            "a key the resource does not hold",
            vec!["Absent"],
            vec!["Application", "CostCentre", "Environment", "Owner"],
        ),
        (
            "a held key beside one the resource does not hold",
            vec!["Owner", "Absent"],
            vec!["Application", "CostCentre", "Environment"],
        ),
        ("no keys at all", vec![], vec![
            "Application",
            "CostCentre",
            "Environment",
            "Owner",
        ]),
        (
            "every key the resource holds",
            vec!["Application", "CostCentre", "Environment", "Owner"],
            vec![],
        ),
    ];

    for (case, removed, left) in rows {
        // A fresh emulator per row, so no row is measured against another's resource.
        let emulator = Emulator::new();
        let arn = emulator.create_appliance(case).await;
        emulator.tag_ok(case, &arn, &held).await;

        let answer = emulator.untag(&arn, &removed).await;
        answer.expect_status(case, 200);

        let expected: TagSet = left
            .iter()
            .map(|key| {
                let value = held
                    .get(*key)
                    .unwrap_or_else(|| panic!("case {case:?}: the row names a held key"));
                ((*key).to_string(), value.clone())
            })
            .collect();
        let reported = emulator.tags_held(case, &arn).await;
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the keys left behind {expected:?}, got {reported:?}"
        );

        // The operation is `@idempotent`: repeating it leaves the same set behind, and the
        // set is PERSISTED, so a read after the clock has moved on reports it too.
        emulator
            .untag(&arn, &removed)
            .await
            .expect_status(case, 200);
        emulator.settle();
        let later = emulator.tags_held(case, &arn).await;
        assert_eq!(
            later, expected,
            "case {case:?}: expected the stored set {expected:?} on a later read, got {later:?}"
        );
    }
}

#[tokio::test]
async fn a_resource_on_its_way_out_cannot_be_untagged() {
    let emulator = Emulator::new();

    // Both statuses a deletion puts an appliance through: the wait for it to confirm the
    // deletion, and the deletion itself.
    for (case, cross_the_span, expected_status) in [
        ("a deleting resource", false, state::STATUS_DELETING),
        ("a deleted resource", true, state::STATUS_DELETED),
    ] {
        let arn = emulator.create_appliance(case).await;
        emulator.settle();
        emulator.tag_ok(case, &arn, &tags(&[("Env", "prod")])).await;
        // As above: the node that came up is what the deletion waits for.
        emulator.register_node(&arn);
        emulator.delete_appliance(case, &arn).await;
        if cross_the_span {
            emulator.settle();
        }

        let answer = emulator.untag(&arn, &["Env"]).await;
        answer.expect_status(case, 409);
        assert_eq!(
            answer.error_code(),
            "ConflictException",
            "case {case:?}: got {}",
            answer.document
        );
        let expected = format!(
            "Cannot untag appliance {}: appliance is in state {expected_status}; must be {}.",
            appliance_id(&arn),
            state::STATUS_AVAILABLE
        );
        assert_eq!(
            answer.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.message()
        );

        // And the set it held is untouched.
        let reported = emulator.tags_held(case, &arn).await;
        assert_eq!(
            reported,
            tags(&[("Env", "prod")]),
            "case {case:?}: a refused call must change no tag, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn the_user_tag_quota_bounds_the_set_a_resource_would_end_up_holding() {
    // RULE: what the quota bounds is the RESULTANT set — the tags the resource would hold once
    // the request had been merged in, counted by key — not how many tags the request carries.
    // The rows differ along everything that generalises over: how many tags the resource
    // already holds, how many of the request's keys are fresh and how many rewrite a held
    // one, and where the resultant count falls relative to the quota.
    let quota = state::MAX_USER_TAGS;
    // (case, how many tags the resource is filled with first, the tags the call carries,
    //  whether the call is accepted).
    let rows: Vec<(&str, usize, TagSet, bool)> = vec![
        ("one fresh key onto an empty set", 0, bulk_tags("fresh-", 1), true),
        (
            "a request that fills the quota in one call",
            0,
            bulk_tags("fresh-", quota),
            true,
        ),
        (
            "a request one tag past the quota in one call",
            0,
            bulk_tags("fresh-", quota + 1),
            false,
        ),
        (
            "the last key the quota admits, onto a nearly full set",
            quota - 1,
            bulk_tags("fresh-", 1),
            true,
        ),
        (
            "one fresh key onto a full set",
            quota,
            bulk_tags("fresh-", 1),
            false,
        ),
        (
            "several fresh keys that only overflow together",
            quota - 2,
            bulk_tags("fresh-", 3),
            false,
        ),
        (
            "a request that only rewrites held keys, on a full set",
            quota,
            tags(&[("tag-0", "rewritten"), ("tag-1", "rewritten")]),
            true,
        ),
        (
            "fresh and held keys together, where only the fresh ones count",
            quota - 1,
            {
                let mut carried = bulk_tags("fresh-", 1);
                carried.insert("tag-0".to_string(), "rewritten".to_string());
                carried
            },
            true,
        ),
    ];

    let expected_refusal = format!("The resultant tag set must not have more than {quota} user tags.");
    for (case, filled, carried, accepted) in rows {
        // A fresh emulator per row, so no row is measured against another's resource.
        let emulator = Emulator::new();
        let arn = emulator.create_appliance(case).await;
        let held = bulk_tags("tag-", filled);
        if filled > 0 {
            emulator.tag_ok(case, &arn, &held).await;
        }

        let answer = emulator.tag(&arn, &carried).await;
        if accepted {
            answer.expect_status(case, 200);
            let mut expected = held.clone();
            for (key, value) in &carried {
                expected.insert(key.clone(), value.clone());
            }
            assert!(
                expected.len() <= quota,
                "case {case:?}: the row must describe a set inside the quota, got {}",
                expected.len()
            );
            let reported = emulator.tags_held(case, &arn).await;
            assert_eq!(
                reported, expected,
                "case {case:?}: expected the merged set {expected:?}, got {reported:?}"
            );
        } else {
            answer.expect_status(case, 400);
            assert_eq!(
                answer.error_code(),
                "ValidationException",
                "case {case:?}: got {}",
                answer.document
            );
            assert_eq!(
                answer.message(),
                expected_refusal,
                "case {case:?}: expected {expected_refusal:?}, got {:?}",
                answer.message()
            );
            // NOTHING of a refused call is stored, not even the keys that would have fitted.
            let reported = emulator.tags_held(case, &arn).await;
            assert_eq!(
                reported, held,
                "case {case:?}: a refused call must store nothing, got {reported:?}"
            );
        }
    }
}

/// How many keys one `TagKeys` list carries, as `TagKeyList`'s own `@length(max: 200)`
/// publishes it (`smithy_query(query="shape",shape="TagKeyList")`).
const MAX_TAG_KEYS: usize = 200;

/// The most characters one tag key carries, as the list's element target `TagKey` publishes it
/// (`@length(min: 1, max: 128)`, `smithy_query(query="shape",shape="TagKey")`).
const MAX_TAG_KEY_LENGTH: usize = 128;

#[tokio::test]
async fn an_untag_outside_the_modelled_bounds_removes_no_tag() {
    // RULE: a removal request held outside one of the bounds `TagKeys` publishes is refused
    // WHOLE — the resource keeps every tag it held, including the keys that request named
    // which were inside every bound — and one inside all of them is accepted and removes
    // exactly the keys it names. The rows differ along what those bounds generalise over: how
    // many keys the list carries, how long one key is, and which characters it carries, each
    // at its published bound and one past it.
    //
    // The TEXT each refusal carries is `tests/all/boundary_refusal_wording.rs`'s rule, and the
    // requirement set a key is held to is shared with it, so one sentence is stated once.
    use crate::boundary_refusal_wording::TAG_KEY_REQUIREMENTS;

    let held = tags(&[
        ("Application", "backup"),
        ("CostCentre", "4711"),
        ("Environment", "staging"),
        ("Owner", "platform"),
        // Every character class the key charset admits, so a row can remove one.
        ("team:a/b=c+d-e@f.g h_1", "every admitted class"),
    ]);

    // `TagKeyList` is `@uniqueItems`, so every generated key is distinct: one key the resource
    // holds beside as many absent ones as the list still admits, and that list plus one.
    let at_the_list_bound: Vec<String> = ::std::iter::once("Owner".to_string())
        .chain((1..MAX_TAG_KEYS).map(|index| format!("absent-{index}")))
        .collect();
    let past_the_list_bound: Vec<String> = at_the_list_bound
        .iter()
        .cloned()
        .chain(::std::iter::once(format!("absent-{MAX_TAG_KEYS}")))
        .collect();

    let list_length_refusal = format!(
        "1 validation error detected: Value at 'tagKeys' failed to satisfy constraint: Member \
         must have length less than or equal to {MAX_TAG_KEYS}"
    );
    let element_refusal = format!(
        "1 validation error detected: Value at 'tagKeys' failed to satisfy constraint: \
         {TAG_KEY_REQUIREMENTS}"
    );

    // (case, the keys the call names, the sentence it is refused with, or None when accepted).
    let rows: Vec<(&str, Vec<String>, Option<String>)> = vec![
        (
            "as many keys as the list admits",
            at_the_list_bound,
            None,
        ),
        (
            "one key more than the list admits",
            past_the_list_bound,
            Some(list_length_refusal),
        ),
        (
            "a key at the length maximum, beside a held one",
            vec!["k".repeat(MAX_TAG_KEY_LENGTH), "Owner".to_string()],
            None,
        ),
        (
            "a key one past the length maximum, beside a held one",
            vec!["k".repeat(MAX_TAG_KEY_LENGTH + 1), "Owner".to_string()],
            Some(element_refusal.clone()),
        ),
        (
            "an empty key, one short of the length minimum, beside a held one",
            vec![String::new(), "Owner".to_string()],
            Some(element_refusal.clone()),
        ),
        (
            "a key outside the admitted charset, beside a held one",
            vec!["cost#centre".to_string(), "Owner".to_string()],
            Some(element_refusal),
        ),
        (
            "a key of every character class the charset admits",
            vec!["team:a/b=c+d-e@f.g h_1".to_string()],
            None,
        ),
    ];

    for (case, named, refusal) in rows {
        // A fresh emulator per row, so no row is measured against another's resource.
        let emulator = Emulator::new();
        let arn = emulator.create_appliance(case).await;
        emulator.tag_ok(case, &arn, &held).await;

        let keys: Vec<&str> = named.iter().map(String::as_str).collect();
        let answer = emulator.untag(&arn, &keys).await;

        let expected: TagSet = match &refusal {
            Some(message) => {
                answer.expect_status(case, 400);
                assert_eq!(
                    answer.error_code(),
                    "ValidationException",
                    "case {case:?}: got {}",
                    answer.document
                );
                assert_eq!(
                    answer.message(),
                    *message,
                    "case {case:?}: expected {message:?}, got {:?}",
                    answer.message()
                );
                // The refusal is of the WHOLE request: not one of the keys it named goes,
                // however well formed that key was on its own.
                held.clone()
            }
            None => {
                answer.expect_status(case, 200);
                held.iter()
                    .filter(|(key, _)| !named.contains(key))
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect()
            }
        };

        let reported = emulator.tags_held(case, &arn).await;
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the stored set {expected:?}, got {reported:?}"
        );

        // And the set is PERSISTED: a read after the clock has moved on reports the same one.
        emulator.settle();
        let later = emulator.tags_held(case, &arn).await;
        assert_eq!(
            later, expected,
            "case {case:?}: expected the stored set {expected:?} on a later read, got {later:?}"
        );
    }
}
