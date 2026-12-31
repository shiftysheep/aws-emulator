// SPDX-License-Identifier: CC0-1.0

//! The Kiro profile lifecycle, end to end over the wire this service really speaks:
//! awsJson1_0, `POST /`, `X-Amz-Target: KiroControlPlaneQDeveloperService.<Operation>`.
//!
//! Every case drives `MultiServiceRouter::dispatch`, so what is asserted is what an SDK
//! client sees: the HTTP status, the JSON body, and the state the next call observes.
//!
//! The rules under test, each exercised over a SET of inputs rather than one request:
//!
//! * `CreateProfile` mints a `profileArn` in the form `ProfileArn`'s pattern admits, for
//!   the region the request was signed for, and STORES the profile under it, so every
//!   later read projects what the create persisted;
//! * "An account can have one profile", so a second create conflicts whatever it asks
//!   for, and the account's slot is free again once the profile is gone;
//! * a `clientToken` replays the profile the first request created, and conflicts when
//!   reused "with a different identity source, profile name, or reference tracker
//!   configuration";
//! * the three asynchronous transitions the model documents are owed by the CLOCK:
//!   `CREATING` then `ACTIVE`, `UPDATING` then `ACTIVE`, `DELETING` then removed — and a
//!   write onto a profile whose transition is outstanding conflicts;
//! * `UpdateProfile` writes the members the request carries and preserves every member it
//!   omits;
//! * `ListUsers` reads the profile's own user set and refuses an ARN naming no profile;
//! * both `@paginated` listings partition their store exactly for any `maxResults`, in key
//!   order, handing back a `nextToken` only while entries remain, and refuse a token this
//!   store did not mint.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_kiroadmin_kirocontrolplaneqdeveloperservice as kiroadmin;
use smithy_server_runtime::MultiServiceRouter;

use kiroadmin::ops::types::{
    CreateProfileInput, IdentitySource, Name, ReferenceTrackerConfiguration, SSOIdentitySource,
};
use kiroadmin::state::{
    profile_arn, service_state, ProfileRecord, UserRecord, PROFILE_STATUS_ACTIVE,
    PROFILE_STATUS_CREATING, PROFILE_STATUS_DELETING, PROFILE_STATUS_UPDATING, PROVISIONING_SPAN,
};

/// The `X-Amz-Target` prefix from the crate's `OPERATIONS.md` wire-protocol section.
const TARGET_PREFIX: &str = "KiroControlPlaneQDeveloperService";

/// The region of the caller's sigv4 credential scope, which every minted ARN carries.
/// Deliberately not the handler's default, so an ARN built from a default instead of from
/// the request fails the assertion.
const REGION: &str = "eu-west-1";

/// A second scope region, so the ARN is shown to come from the request.
const OTHER_REGION: &str = "ap-southeast-2";

/// The account segment of every ARN a generated emulator presents.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// How many characters `ProfileArn`'s pattern admits after `profile/` in the form a
/// minted id takes (`([a-zA-Z0-9]{12}|[a-z0-9]{24})`).
const PROFILE_ID_CHARACTERS: usize = 12;

/// `maxResults`' modelled range for both listings (`smithy_query operation=ListProfiles`:
/// range 1..100).
const MAX_RESULTS_MIN: i64 = 1;
const MAX_RESULTS_MAX: i64 = 100;

/// The values `RecommendationsWithReferencesPreference` admits
/// (`smithy_query shape=RecommendationsWithReferencesPreference`).
const RECOMMENDATIONS_WITH_REFERENCES: [&str; 2] = ["ALLOW", "BLOCK"];

/// An IAM Identity Center instance ARN of the form `SSOInstanceArn`'s pattern admits
/// (`^arn:aws(-[a-z]{1,5}){0,3}:sso:::instance/(sso)?ins-[a-zA-Z0-9-.]{16}$`).
const SSO_INSTANCE_ARN: &str = "arn:aws:sso:::instance/ssoins-1234567890abcdef";

/// A role ARN of the form `RoleArn`'s pattern admits.
const JIT_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/KiroJustInTime";

/// A KMS key ARN of the form `ResourceArn`'s pattern admits.
const KMS_KEY_ARN: &str =
    "arn:aws:kms:eu-west-1:000000000000:key/0123abcd-4567-89ef-0123-456789abcdef";

/// A syntactically valid `profileArn` no create in this suite ever mints.
const UNKNOWN_PROFILE_ARN: &str =
    "arn:aws:codewhisperer:eu-west-1:000000000000:profile/ZZZZ99999999";

/// A Kiro Admin emulator and the one wire path into it.
struct Emulator {
    engine: Arc<engine::InMemoryEngine>,
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are the emulator's concern, not this service's.
        router.set_request_authentication(false);
        router.register_service(kiroadmin::EmulatedService::new(Arc::clone(&engine)));
        Self { engine, router }
    }

    /// One awsJson1_0 call, signed for `region`. Returns the status and parsed body.
    async fn call_in(&self, region: &str, operation: &str, body: Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("q.{region}.amazonaws.com"))
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/q/aws4_request, \
                     SignedHeaders=host;x-amz-target, Signature=0"
                ),
            )
            .body(bytes::Bytes::from(body.to_string()))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let raw = response.into_body();
        let payload = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or_else(|error| {
                panic!(
                    "{operation} answered {status} with a body that is not JSON ({error}): {}",
                    String::from_utf8_lossy(&raw)
                )
            })
        };
        (status, payload)
    }

    async fn call(&self, operation: &str, body: Value) -> (u16, Value) {
        self.call_in(REGION, operation, body).await
    }

    /// `call`, asserting a 200.
    async fn ok(&self, case: &str, operation: &str, body: Value) -> Value {
        let (status, payload) = self.call(operation, body.clone()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from {operation} {body}, got {status} with {payload}"
        );
        payload
    }

    /// Cross the span the clock owes a transition, without waiting for it: the emulator's
    /// own clock is moved on, so every due instant an earlier call recorded is passed.
    fn settle(&self) {
        service_common::clock::advance(&*self.engine, PROVISIONING_SPAN)
            .expect("the shared in-memory engine holds a clock");
    }

    /// The one profile `ListProfiles` reports, and nothing else.
    async fn only_profile(&self, case: &str) -> Value {
        let page = self.ok(case, "ListProfiles", json!({})).await;
        let profiles = profiles_of(&page);
        assert_eq!(
            profiles.len(),
            1,
            "case {case:?}: expected ListProfiles to report exactly one profile, got {page}"
        );
        profiles
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the single profile is present"))
    }
}

/// The awsJson error code: the `__type` discriminator, without its namespace.
fn error_code(payload: &Value) -> String {
    payload
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The `message` of an error envelope.
fn error_message(payload: &Value) -> String {
    payload
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The `profiles` of a `ListProfiles` response.
fn profiles_of(page: &Value) -> Vec<Value> {
    page.get("profiles")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("ListProfiles returned no profiles member: {page}"))
        .clone()
}

/// The `users` of a `ListUsers` response.
fn users_of(page: &Value) -> Vec<Value> {
    page.get("users")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("ListUsers returned no users member: {page}"))
        .clone()
}

/// A string member of a JSON object, or the empty string when it is absent.
fn text(value: &Value, member: &str) -> String {
    value
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Assert `arn` is a profile ARN of the form `ProfileArn`'s pattern admits, minted for
/// `region`.
fn assert_profile_arn(case: &str, region: &str, arn: &str) {
    let prefix = format!("arn:aws:codewhisperer:{region}:{ACCOUNT}:profile/");
    let Some(id) = arn.strip_prefix(&prefix) else {
        panic!("case {case:?}: expected a profileArn starting {prefix:?}, got {arn:?}");
    };
    assert_eq!(
        id.len(),
        PROFILE_ID_CHARACTERS,
        "case {case:?}: expected a {PROFILE_ID_CHARACTERS}-character profile id, got {id:?}"
    );
    assert!(
        id.chars().all(|character| character.is_ascii_alphanumeric()),
        "case {case:?}: expected an alphanumeric profile id, got {id:?}"
    );
}

/// An `identitySource` that names an IAM Identity Center instance.
fn sso_source() -> Value {
    json!({
        "ssoIdentitySource": {
            "instanceArn": SSO_INSTANCE_ARN,
            "ssoRegion": REGION,
        }
    })
}

/// A `CreateProfile` body carrying every member this slice stores.
fn create_body(profile_name: &str) -> Value {
    json!({
        "profileName": profile_name,
        "identitySource": sso_source(),
        "referenceTrackerConfiguration": {"recommendationsWithReferences": "BLOCK"},
        "description": "the teams first profile",
        "kmsKeyArn": KMS_KEY_ARN,
        "tags": [{"key": "team", "value": "platform"}],
    })
}

/// The stored profile a seeding helper persists, as `CreateProfile` would have carried it.
fn seed_input(profile_name: &str) -> CreateProfileInput {
    CreateProfileInput {
        identity_source: IdentitySource::ssoIdentitySource(SSOIdentitySource {
            instance_arn: SSO_INSTANCE_ARN.to_string(),
            sso_region: Some(REGION.to_string()),
        }),
        profile_name: profile_name.to_string(),
        description: Some("seeded".to_string()),
        reference_tracker_configuration: ReferenceTrackerConfiguration {
            recommendations_with_references: "BLOCK".to_string(),
        },
        client_token: None,
        kms_key_arn: None,
        tags: None,
    }
}

/// Put `count` profiles into the store directly, answering their ARNs in the order the
/// listings must report them.
///
/// `CreateProfile` admits one profile per account, so a store holding several can only be
/// arranged here — and partitioning a store of several is exactly what the two listings'
/// `maxResults`/`nextToken` contract is about.
fn seed_profiles(emulator: &Emulator, count: usize) -> Vec<String> {
    let now = service_common::clock::now(&*emulator.engine);
    let state =
        service_state(&*emulator.engine).expect("the shared engine holds this service's store");
    let mut store = state.lock();
    let mut arns = Vec::new();
    for index in 0..count {
        let name = format!("seeded{index}");
        let profile_id = store.mint_profile_id(&name, REGION);
        let arn = profile_arn(REGION, &profile_id);
        store.profiles.insert(
            arn.clone(),
            ProfileRecord::new(arn.clone(), seed_input(&name), now),
        );
        arns.push(arn);
    }
    drop(store);
    // Seeded profiles were stored CREATING like any other; cross the span so the listings
    // report them settled.
    emulator.settle();
    arns.sort();
    arns
}

/// Put `count` users into the stored profile `arn`, answering their ids in `userId` order.
fn seed_users(emulator: &Emulator, arn: &str, count: usize) -> Vec<String> {
    let state =
        service_state(&*emulator.engine).expect("the shared engine holds this service's store");
    let mut store = state.lock();
    let record = store
        .profiles
        .get_mut(arn)
        .unwrap_or_else(|| panic!("the seeded profile {arn} is stored"));
    let mut ids = Vec::new();
    for index in 0..count {
        let user_id = format!("user-{index:02}");
        record.users.insert(
            user_id.clone(),
            UserRecord {
                user_id: user_id.clone(),
                name: Some(format!("user{index}@example.test")),
                full_name: Some(Name {
                    family_name: Some("Rivera".to_string()),
                    given_name: Some(format!("Ana{index}")),
                }),
            },
        );
        ids.push(user_id);
    }
    ids.sort();
    ids
}

/// One `@paginated` listing: the operation, the request members that scope it, the member
/// each entry is keyed by, and how a page's entries are read.
struct Listing {
    operation: &'static str,
    base: Value,
    key: &'static str,
    entries_of: fn(&Value) -> Vec<Value>,
}

/// Walk every page of a listing, answering the key of each entry in the order the pages
/// reported them, and asserting a `nextToken` is handed back only while entries remain.
async fn walk(
    emulator: &Emulator,
    case: &str,
    listing: &Listing,
    max_results: i64,
    expected_total: usize,
) -> Vec<String> {
    let Listing {
        operation,
        base,
        key,
        entries_of,
    } = listing;
    let mut seen = Vec::new();
    let mut next_token: Option<String> = None;
    // One more request than the pages the store can fill, so a token that never retires
    // fails here instead of looping forever.
    let page_budget = expected_total + 2;
    for page_index in 0..=page_budget {
        let mut body = base.clone();
        body["maxResults"] = json!(max_results);
        if let Some(token) = next_token.take() {
            body["nextToken"] = json!(token);
        }
        let page = emulator.ok(case, operation, body).await;
        let entries = entries_of(&page);
        assert!(
            entries.len() <= usize::try_from(max_results).unwrap_or(usize::MAX),
            "case {case:?} page {page_index}: expected at most {max_results} entries, got {}",
            entries.len()
        );
        for entry in &entries {
            seen.push(text(entry, key));
        }
        match page.get("nextToken").and_then(Value::as_str) {
            Some(token) => next_token = Some(token.to_string()),
            None => break,
        }
    }
    assert_eq!(
        seen.len(),
        expected_total,
        "case {case:?}: expected the pages to cover all {expected_total} entries, got {seen:?}"
    );
    seen
}

#[tokio::test]
async fn create_profile_stores_the_profile_under_the_arn_it_reports() {
    // One row per identity source the model admits, plus the region the ARN is minted for.
    let cases: Vec<(&str, &str, Value)> = vec![
        ("an IAM Identity Center source", REGION, sso_source()),
        (
            "an external source subscribed by an admin",
            REGION,
            json!({"externalIdentitySource": {
                "issuerUrl": "https://login.example.test/oidc",
                "clientId": "kiro-client",
                "subscriptionStartType": "ADMIN",
            }}),
        ),
        (
            "an external source subscribed just in time",
            OTHER_REGION,
            json!({"externalIdentitySource": {
                "issuerUrl": "https://login.example.test/oidc",
                "clientId": "kiro-client",
                "subscriptionStartType": "JUST_IN_TIME",
                "jitSubscriptionRoleArn": JIT_ROLE_ARN,
            }}),
        ),
    ];

    for (case, region, identity_source) in cases {
        for preference in RECOMMENDATIONS_WITH_REFERENCES {
            let case = &format!("{case} with recommendationsWithReferences {preference}");
            let emulator = Emulator::new();
            let (status, created) = emulator
                .call_in(
                    region,
                    "CreateProfile",
                    json!({
                        "profileName": "demo",
                        "description": "demo profile",
                        "identitySource": identity_source,
                        "referenceTrackerConfiguration": {
                            "recommendationsWithReferences": preference,
                        },
                    }),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 from CreateProfile, got {status} with {created}"
            );
            let arn = text(&created, "profileArn");
            assert_profile_arn(case, region, &arn);

            // The record is STORED under the ARN the create reported: the listing
            // projects it rather than echoing the request.
            let profile = emulator.only_profile(case).await;
            assert_eq!(
                text(&profile, "arn"),
                arn,
                "case {case:?}: expected ListProfiles to report the created ARN, got {profile}"
            );
            assert_eq!(
                text(&profile, "profileName"),
                "demo",
                "case {case:?}: expected the stored profileName, got {profile}"
            );
            assert_eq!(
                text(&profile, "description"),
                "demo profile",
                "case {case:?}: expected the stored description, got {profile}"
            );
            assert_eq!(
                text(&profile, "status"),
                PROFILE_STATUS_CREATING,
                "case {case:?}: CreateProfile documents the profile is {PROFILE_STATUS_CREATING} \
                 until it is {PROFILE_STATUS_ACTIVE}, got {profile}"
            );
            assert_eq!(
                profile.get("creditPools"),
                None,
                "case {case:?}: Profile$creditPools is absent until the credit pool is created, \
                 got {profile}"
            );
            // `identityDetails` reports the source the create persisted, member for
            // member, and never the SCIM endpoint nothing here serves.
            let details = profile
                .get("identityDetails")
                .unwrap_or_else(|| panic!("case {case:?}: expected identityDetails in {profile}"));
            match identity_source.get("ssoIdentitySource") {
                Some(source) => {
                    let reported = details.get("ssoIdentityDetails").unwrap_or_else(|| {
                        panic!("case {case:?}: expected ssoIdentityDetails in {details}")
                    });
                    assert_eq!(
                        text(reported, "instanceArn"),
                        text(source, "instanceArn"),
                        "case {case:?}: expected the stored instanceArn, got {reported}"
                    );
                    assert_eq!(
                        text(reported, "ssoRegion"),
                        text(source, "ssoRegion"),
                        "case {case:?}: expected the stored ssoRegion, got {reported}"
                    );
                }
                None => {
                    let source = identity_source
                        .get("externalIdentitySource")
                        .unwrap_or_else(|| panic!("case {case:?}: a source is set"));
                    let reported = details.get("externalIdentityDetails").unwrap_or_else(|| {
                        panic!("case {case:?}: expected externalIdentityDetails in {details}")
                    });
                    for member in ["issuerUrl", "clientId", "subscriptionStartType"] {
                        assert_eq!(
                            text(reported, member),
                            text(source, member),
                            "case {case:?}: expected the stored {member}, got {reported}"
                        );
                    }
                    assert_eq!(
                        reported.get("scimEndpoint"),
                        None,
                        "case {case:?}: nothing serves a SCIM endpoint, so none is reported, got \
                         {reported}"
                    );
                }
            }

            // The transition the clock owes: once the span has passed, the profile is
            // ACTIVE, and nothing else about it changed.
            emulator.settle();
            let settled = emulator.only_profile(case).await;
            assert_eq!(
                text(&settled, "status"),
                PROFILE_STATUS_ACTIVE,
                "case {case:?}: expected the clock to settle the profile to \
                 {PROFILE_STATUS_ACTIVE}, got {settled}"
            );
            assert_eq!(
                text(&settled, "arn"),
                arn,
                "case {case:?}: settling must not change the ARN, got {settled}"
            );
        }
    }
}

#[tokio::test]
async fn an_identity_source_whose_members_do_not_hold_together_is_refused() {
    // Each row is a documented rule the model states but cannot express as a constraint.
    let cases: Vec<(&str, Value, &str)> = vec![
        (
            "an IAM Identity Center source without its region",
            json!({"ssoIdentitySource": {"instanceArn": SSO_INSTANCE_ARN}}),
            "ssoRegion",
        ),
        (
            "a just-in-time external source without its role",
            json!({"externalIdentitySource": {
                "issuerUrl": "https://login.example.test/oidc",
                "clientId": "kiro-client",
                "subscriptionStartType": "JUST_IN_TIME",
            }}),
            "jitSubscriptionRoleArn",
        ),
        (
            "an admin-subscribed external source carrying a just-in-time role",
            json!({"externalIdentitySource": {
                "issuerUrl": "https://login.example.test/oidc",
                "clientId": "kiro-client",
                "subscriptionStartType": "ADMIN",
                "jitSubscriptionRoleArn": JIT_ROLE_ARN,
            }}),
            "jitSubscriptionRoleArn",
        ),
    ];

    for (case, identity_source, member) in cases {
        let emulator = Emulator::new();
        let (status, refusal) = emulator
            .call(
                "CreateProfile",
                json!({
                    "profileName": "demo",
                    "identitySource": identity_source,
                    "referenceTrackerConfiguration": {"recommendationsWithReferences": "ALLOW"},
                }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {refusal}"
        );
        assert_eq!(
            error_code(&refusal),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {refusal}"
        );
        assert!(
            error_message(&refusal).contains(member),
            "case {case:?}: expected the refusal to name {member}, got {refusal}"
        );
        assert_eq!(
            profiles_of(&emulator.ok(case, "ListProfiles", json!({})).await).len(),
            0,
            "case {case:?}: a refused create must store nothing"
        );
    }
}

#[tokio::test]
async fn an_account_holds_one_profile() {
    let emulator = Emulator::new();
    let created = emulator
        .ok("the account's first profile", "CreateProfile", create_body("demo"))
        .await;
    let arn = text(&created, "profileArn");
    emulator.settle();

    // Every row is a second create: the same name, a different name, a different identity
    // source. "An account can have one profile", so each conflicts.
    let cases: Vec<(&str, Value)> = vec![
        ("the same profileName", create_body("demo")),
        ("a different profileName", create_body("another")),
        (
            "a different identity source",
            json!({
                "profileName": "external",
                "identitySource": {"externalIdentitySource": {
                    "issuerUrl": "https://login.example.test/oidc",
                    "clientId": "kiro-client",
                }},
                "referenceTrackerConfiguration": {"recommendationsWithReferences": "ALLOW"},
            }),
        ),
    ];

    for (case, body) in cases {
        let (status, refusal) = emulator.call("CreateProfile", body).await;
        assert_eq!(
            status, 409,
            "case {case:?}: expected HTTP 409, got {status} with {refusal}"
        );
        assert_eq!(
            error_code(&refusal),
            "ConflictException",
            "case {case:?}: expected a ConflictException, got {refusal}"
        );
        assert!(
            error_message(&refusal).contains(&arn),
            "case {case:?}: expected the refusal to name the profile already holding the \
             account's slot ({arn}), got {refusal}"
        );
        let profile = emulator.only_profile(case).await;
        assert_eq!(
            text(&profile, "profileName"),
            "demo",
            "case {case:?}: a refused create must not touch the stored profile, got {profile}"
        );
    }

    // And the slot is free again once the profile is gone.
    emulator
        .ok("deleting the account's profile", "DeleteProfile", json!({"profileArn": arn}))
        .await;
    emulator.settle();
    let replacement = emulator
        .ok("creating a replacement", "CreateProfile", create_body("another"))
        .await;
    assert_ne!(
        text(&replacement, "profileArn"),
        arn,
        "case the replacement profile: expected a freshly minted ARN, got the deleted one"
    );
}

#[tokio::test]
async fn a_client_token_replays_the_profile_it_created() {
    let token = "a-client-token-the-sdk-generated";
    let emulator = Emulator::new();
    let mut body = create_body("demo");
    body["clientToken"] = json!(token);
    let created = emulator
        .ok("the first request carrying the token", "CreateProfile", body.clone())
        .await;
    let arn = text(&created, "profileArn");

    // A retry of the SAME request answers with the SAME profile, and the account still
    // holds exactly one.
    for attempt in 1..=3 {
        let case = &format!("retry {attempt} of the identical request");
        let replayed = emulator.ok(case, "CreateProfile", body.clone()).await;
        assert_eq!(
            text(&replayed, "profileArn"),
            arn,
            "case {case:?}: expected the token to replay the profile the first request created"
        );
        emulator.only_profile(case).await;
    }

    // Reusing the token "with a different identity source, profile name, or reference
    // tracker configuration" conflicts — one row per member the model names.
    let cases: Vec<(&str, Value)> = vec![
        ("a different profileName", json!("renamed")),
        ("a different identity source", Value::Null),
        ("a different reference tracker configuration", Value::Null),
    ];
    for (index, (case, renamed)) in cases.into_iter().enumerate() {
        let mut reused = body.clone();
        match index {
            0 => reused["profileName"] = renamed,
            1 => {
                reused["identitySource"] = json!({"ssoIdentitySource": {
                    "instanceArn": SSO_INSTANCE_ARN,
                    "ssoRegion": OTHER_REGION,
                }});
            }
            _ => {
                reused["referenceTrackerConfiguration"] =
                    json!({"recommendationsWithReferences": "ALLOW"});
            }
        }
        let (status, refusal) = emulator.call("CreateProfile", reused).await;
        assert_eq!(
            status, 409,
            "case {case:?}: expected HTTP 409, got {status} with {refusal}"
        );
        assert_eq!(
            error_code(&refusal),
            "ConflictException",
            "case {case:?}: expected a ConflictException, got {refusal}"
        );
        assert!(
            error_message(&refusal).contains(token),
            "case {case:?}: expected the refusal to name the reused client token, got {refusal}"
        );
    }
}

#[tokio::test]
async fn update_profile_writes_only_the_members_the_request_carries() {
    // Each row is a subset of the members `UpdateProfile` accepts, and the values the
    // stored profile must hold afterwards.
    let cases: Vec<(&str, Value, &str, &str, &str)> = vec![
        (
            "no member at all",
            json!({}),
            "demo",
            "the teams first profile",
            "BLOCK",
        ),
        (
            "only the description",
            json!({"description": "renamed"}),
            "demo",
            "renamed",
            "BLOCK",
        ),
        (
            "only the profileName",
            json!({"profileName": "renamed"}),
            "renamed",
            "the teams first profile",
            "BLOCK",
        ),
        (
            "only the reference tracker configuration",
            json!({"referenceTrackerConfiguration": {"recommendationsWithReferences": "ALLOW"}}),
            "demo",
            "the teams first profile",
            "ALLOW",
        ),
        (
            "only the encryption key",
            json!({"kmsKeyArn": KMS_KEY_ARN}),
            "demo",
            "the teams first profile",
            "BLOCK",
        ),
        (
            "the name and the description together",
            json!({"profileName": "renamed", "description": "renamed too"}),
            "renamed",
            "renamed too",
            "BLOCK",
        ),
    ];

    for (case, changes, expected_name, expected_description, expected_preference) in cases {
        let emulator = Emulator::new();
        let created = emulator
            .ok(case, "CreateProfile", create_body("demo"))
            .await;
        let arn = text(&created, "profileArn");
        emulator.settle();

        let mut body = changes;
        body["profileArn"] = json!(arn);
        let updated = emulator.ok(case, "UpdateProfile", body).await;
        assert_eq!(
            text(&updated, "profileArn"),
            arn,
            "case {case:?}: expected UpdateProfile to answer with the profile it wrote"
        );

        // "The update is asynchronous: the profile status is UPDATING until the update
        // finishes, and then ACTIVE."
        let updating = emulator.only_profile(case).await;
        assert_eq!(
            text(&updating, "status"),
            PROFILE_STATUS_UPDATING,
            "case {case:?}: expected the profile to be {PROFILE_STATUS_UPDATING}, got {updating}"
        );
        emulator.settle();

        let settled = emulator.only_profile(case).await;
        assert_eq!(
            text(&settled, "status"),
            PROFILE_STATUS_ACTIVE,
            "case {case:?}: expected the clock to settle the update, got {settled}"
        );
        assert_eq!(
            text(&settled, "profileName"),
            expected_name,
            "case {case:?}: expected profileName {expected_name:?}, got {settled}"
        );
        assert_eq!(
            text(&settled, "description"),
            expected_description,
            "case {case:?}: expected description {expected_description:?}, got {settled}"
        );
        // `recommendationsWithReferences` is not a member of `Profile`, so it is read back
        // through the one later write that would overwrite it: a second update that
        // carries only the description must leave it as this one set it.
        let mut probe = json!({"description": "probe"});
        probe["profileArn"] = json!(arn);
        emulator.ok(case, "UpdateProfile", probe).await;
        emulator.settle();
        let stored_preference = {
            let state = service_state(&*emulator.engine)
                .expect("the shared engine holds this service's store");
            let store = state.lock();
            store
                .profiles
                .get(&arn)
                .map(|record| record.reference_tracker.recommendations_with_references.clone())
                .unwrap_or_default()
        };
        assert_eq!(
            stored_preference, expected_preference,
            "case {case:?}: expected the stored recommendationsWithReferences to stay \
             {expected_preference:?}, got {stored_preference:?}"
        );
    }
}

#[tokio::test]
async fn a_write_onto_a_profile_mid_transition_or_onto_no_profile_is_refused() {
    for operation in ["UpdateProfile", "DeleteProfile"] {
        // An ARN naming no stored profile.
        let emulator = Emulator::new();
        let case = &format!("{operation} on an ARN naming no profile");
        let (status, refusal) = emulator
            .call(operation, json!({"profileArn": UNKNOWN_PROFILE_ARN}))
            .await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected HTTP 404, got {status} with {refusal}"
        );
        assert_eq!(
            error_code(&refusal),
            "ResourceNotFoundException",
            "case {case:?}: expected a ResourceNotFoundException, got {refusal}"
        );
        assert!(
            error_message(&refusal).contains(UNKNOWN_PROFILE_ARN),
            "case {case:?}: expected the refusal to name the ARN the request carried, got {refusal}"
        );

        // A profile whose create has not settled yet.
        let case = &format!("{operation} while the create is outstanding");
        let created = emulator
            .ok(case, "CreateProfile", create_body("demo"))
            .await;
        let arn = text(&created, "profileArn");
        let (status, refusal) = emulator.call(operation, json!({"profileArn": arn})).await;
        assert_eq!(
            status, 409,
            "case {case:?}: expected HTTP 409, got {status} with {refusal}"
        );
        assert_eq!(
            error_code(&refusal),
            "ConflictException",
            "case {case:?}: expected a ConflictException, got {refusal}"
        );
        assert!(
            error_message(&refusal).contains(PROFILE_STATUS_CREATING),
            "case {case:?}: expected the refusal to name the status the profile is in, got \
             {refusal}"
        );
    }
}

#[tokio::test]
async fn delete_profile_removes_the_record() {
    let emulator = Emulator::new();
    let created = emulator
        .ok("the profile to delete", "CreateProfile", create_body("demo"))
        .await;
    let arn = text(&created, "profileArn");
    emulator.settle();

    let deleted = emulator
        .ok("deleting the profile", "DeleteProfile", json!({"profileArn": arn}))
        .await;
    assert_eq!(
        deleted,
        json!({}),
        "case deleting the profile: DeleteProfile declares no output members, got {deleted}"
    );

    // "Deletion is asynchronous: the profile status is DELETING until the profile is
    // removed", so the record is still reported, in that status, and a second delete
    // conflicts rather than removing it twice.
    let deleting = emulator.only_profile("the deleting profile").await;
    assert_eq!(
        text(&deleting, "status"),
        PROFILE_STATUS_DELETING,
        "case the deleting profile: expected {PROFILE_STATUS_DELETING}, got {deleting}"
    );
    let (status, refusal) = emulator
        .call("DeleteProfile", json!({"profileArn": arn}))
        .await;
    assert_eq!(
        status, 409,
        "case a second delete while the first is outstanding: expected HTTP 409, got {status} \
         with {refusal}"
    );

    // Once the clock has crossed the span the record is gone: the listing no longer holds
    // it and a later delete answers the modelled 404.
    emulator.settle();
    let page = emulator
        .ok("after the deletion settled", "ListProfiles", json!({}))
        .await;
    assert_eq!(
        profiles_of(&page).len(),
        0,
        "case after the deletion settled: expected the profile to be gone, got {page}"
    );
    let (status, refusal) = emulator
        .call("DeleteProfile", json!({"profileArn": arn}))
        .await;
    assert_eq!(
        status, 404,
        "case deleting a removed profile: expected HTTP 404, got {status} with {refusal}"
    );
    assert_eq!(
        error_code(&refusal),
        "ResourceNotFoundException",
        "case deleting a removed profile: expected a ResourceNotFoundException, got {refusal}"
    );
    let (status, refusal) = emulator
        .call("ListUsers", json!({"profileArn": arn}))
        .await;
    assert_eq!(
        status, 404,
        "case listing the users of a removed profile: expected HTTP 404, got {status} with \
         {refusal}"
    );
}

#[tokio::test]
async fn list_users_reads_the_profiles_own_user_set() {
    let emulator = Emulator::new();
    let created = emulator
        .ok("a fresh profile", "CreateProfile", create_body("demo"))
        .await;
    let arn = text(&created, "profileArn");
    emulator.settle();

    // Nothing provisions a user into a fresh profile, so its user set is empty — and that
    // is a 200 with no users, not a canned list.
    let page = emulator
        .ok("a fresh profile", "ListUsers", json!({"profileArn": arn}))
        .await;
    assert_eq!(
        users_of(&page).len(),
        0,
        "case a fresh profile: expected no users, got {page}"
    );

    // An ARN naming no profile is the modelled 404, which is what proves the read resolves
    // the profile rather than answering from nothing.
    let (status, refusal) = emulator
        .call("ListUsers", json!({"profileArn": UNKNOWN_PROFILE_ARN}))
        .await;
    assert_eq!(
        status, 404,
        "case an unknown profileArn: expected HTTP 404, got {status} with {refusal}"
    );
    assert_eq!(
        error_code(&refusal),
        "ResourceNotFoundException",
        "case an unknown profileArn: expected a ResourceNotFoundException, got {refusal}"
    );

    // With users in the profile's set, the listing reports them, member for member.
    let ids = seed_users(&emulator, &arn, 3);
    let page = emulator
        .ok("a profile with users", "ListUsers", json!({"profileArn": arn}))
        .await;
    let reported: Vec<String> = users_of(&page)
        .iter()
        .map(|user| text(user, "userId"))
        .collect();
    assert_eq!(
        reported, ids,
        "case a profile with users: expected the stored user set in userId order, got {page}"
    );
    let first = users_of(&page)
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("the first user is present"));
    assert_eq!(
        text(&first, "name"),
        "user0@example.test",
        "case a profile with users: expected the stored name, got {first}"
    );
    assert_eq!(
        first
            .get("fullName")
            .map(|full_name| text(full_name, "givenName"))
            .unwrap_or_default(),
        "Ana0",
        "case a profile with users: expected the stored fullName, got {first}"
    );
}

#[tokio::test]
async fn both_listings_partition_their_store_for_any_max_results() {
    const SEEDED: usize = 5;

    let emulator = Emulator::new();
    let arns = seed_profiles(&emulator, SEEDED);
    let users = seed_users(&emulator, &arns[0], SEEDED);
    let listings = [
        Listing {
            operation: "ListProfiles",
            base: json!({}),
            key: "arn",
            entries_of: profiles_of,
        },
        Listing {
            operation: "ListUsers",
            base: json!({"profileArn": arns[0]}),
            key: "userId",
            entries_of: users_of,
        },
    ];
    let expected = [arns.clone(), users.clone()];

    // Every page size from one to past the store's length, plus each published bound.
    let mut sizes: Vec<i64> = (1..=i64::try_from(SEEDED).unwrap_or(1) + 2).collect();
    sizes.push(MAX_RESULTS_MIN);
    sizes.push(MAX_RESULTS_MAX);
    for max_results in sizes {
        for (listing, expected) in listings.iter().zip(expected.iter()) {
            let case = &format!("{} with maxResults {max_results}", listing.operation);
            let seen = walk(&emulator, case, listing, max_results, SEEDED).await;
            assert_eq!(
                &seen, expected,
                "case {case:?}: expected the pages to partition the store in {} order",
                listing.key
            );
        }
    }

    // One past each published bound is refused by the modelled range.
    for max_results in [MAX_RESULTS_MIN - 1, MAX_RESULTS_MAX + 1] {
        let case = &format!("maxResults {max_results}");
        let (status, refusal) = emulator
            .call("ListProfiles", json!({"maxResults": max_results}))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for a maxResults outside the modelled range, got \
             {status} with {refusal}"
        );
    }
}

#[tokio::test]
async fn a_next_token_this_store_did_not_mint_is_refused() {
    let emulator = Emulator::new();
    let arns = seed_profiles(&emulator, 2);

    // A token another store minted: the same codec and the same cursor, under a key this
    // store does not hold. Its SHAPE is a token's, so only the authenticator can refuse it.
    let foreign = service_common::page_tokens::PageTokenKey::new();
    let foreign_token = service_common::page_tokens::page_token(&foreign, &arns[0]);
    // A value of the right shape carrying no authenticator at all.
    let short_token = aws_smithy_types::base64::encode("where-was-i");

    for (case, token) in [
        ("a token another store minted", foreign_token),
        ("a token too short to carry an authenticator", short_token),
    ] {
        for (operation, body) in [
            ("ListProfiles", json!({})),
            ("ListUsers", json!({"profileArn": arns[0]})),
        ] {
            let case = &format!("{operation} with {case}");
            let mut body = body;
            body["nextToken"] = json!(token);
            let (status, refusal) = emulator.call(operation, body).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with {refusal}"
            );
            assert_eq!(
                error_code(&refusal),
                "ValidationException",
                "case {case:?}: expected a ValidationException, got {refusal}"
            );
            assert!(
                error_message(&refusal).contains("nextToken"),
                "case {case:?}: expected the refusal to name nextToken, got {refusal}"
            );
        }
    }
}
