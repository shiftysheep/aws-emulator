// SPDX-License-Identifier: CC0-1.0

//! The modelled `@pattern` of a member a request body NESTS, applied.
//!
//! The rule under test: a member's `@pattern` is a rule about the REQUEST wherever that member
//! sits — at an operation input's top level, or inside a structure the body nests — and AWS
//! holds a value to it END TO END. So the Amazon S3 location of a deployment package and of a
//! layer archive is judged by the same expression as the one `UpdateFunctionCode` declares at
//! its own top level: a bucket name whose "no trailing dot" requirement the model writes as a
//! look-around (`^[0-9A-Za-z\.\-_]*(?<!\.)$`, which the engine behind the request boundary
//! cannot compile at all) is satisfied only by a name that expression accounts for. A value
//! outside it is refused with the modelled 400 `ValidationException`, the clause naming the
//! member the value was held in and quoting the value, and NOTHING is created.
//!
//! The second test pins the BOUNDARY of that rule: the single-line class this service applies
//! to the UNANCHORED open expression of the CORS shapes
//! (`crate::function_url_cors_member_values`) is NOT stated for the anchored spelling an Amazon
//! S3 key and a layer's licence declare. What stands there is the request boundary's own
//! reading of that spelling, which the second test pins — so the exclusion cannot be read as
//! leaving the member unjudged, nor as this service having extended the requirement past what
//! the boundary enforces over a member that may carry a licence TEXT.
//!
//! The rows span what the rule generalises over: the three carriers of a code location this
//! model declares (the nested `Code` of `CreateFunction`, the nested `Content` of
//! `PublishLayerVersion`, and `UpdateFunctionCode`'s top-level members, which the boundary
//! itself reaches), the ways a bucket name falls outside the expression, and the names it
//! admits.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_url_data_plane::{control, given_function, router_on, Answer};

/// The error code the model declares for a request outside a modelled constraint, at HTTP 400.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// A handler the created function would run; nothing here invokes one.
const HANDLER: &str = "def lambda_handler(event, context):\n    return {}\n";

/// A well-formed execution role ARN, satisfying the model's `RoleArn` pattern.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The wire error code of an answer, with any `namespace#` prefix dropped.
fn error_code(answer: &Answer) -> String {
    let raw = answer
        .json()
        .get("__type")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| answer.header("x-amzn-errortype"))
        .unwrap_or_else(|| answer.text());
    raw.rsplit('#').next().unwrap_or(&raw).to_string()
}

/// The `message` of an answer, under either casing the JSON envelopes use.
fn message(answer: &Answer) -> String {
    let body = answer.json();
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .map_or_else(|| answer.text(), str::to_string)
}

/// Which call carries the Amazon S3 location a row drives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Carried {
    /// `CreateFunction`'s nested `Code`.
    CreateFunctionCode,
    /// `PublishLayerVersion`'s nested `Content`.
    LayerVersionContent,
    /// `UpdateFunctionCode`'s own top-level members.
    UpdateFunctionCodeMembers,
}

/// One carrier of an Amazon S3 code location: how a case reads, which call carries it, and the
/// member paths a clause about its bucket and its key are stated at.
struct Carrier {
    /// How a case names it.
    case: &'static str,
    /// Which call carries the location.
    carried: Carried,
    /// The member path a clause about the bucket is stated at.
    bucket_path: &'static str,
    /// The member path a clause about the key is stated at.
    key_path: &'static str,
}

/// The three carriers, in the order the cases below drive them.
const CARRIERS: &[Carrier] = &[
    Carrier {
        case: "CreateFunction's nested Code",
        carried: Carried::CreateFunctionCode,
        bucket_path: "code.s3Bucket",
        key_path: "code.s3Key",
    },
    Carrier {
        case: "PublishLayerVersion's nested Content",
        carried: Carried::LayerVersionContent,
        bucket_path: "content.s3Bucket",
        key_path: "content.s3Key",
    },
    Carrier {
        case: "UpdateFunctionCode's own members",
        carried: Carried::UpdateFunctionCodeMembers,
        bucket_path: "s3Bucket",
        key_path: "s3Key",
    },
];

/// Drive one carrier with the Amazon S3 location `location` names, and answer what it was told.
async fn with_location(
    router: &MultiServiceRouter,
    carrier: &Carrier,
    location: &Value,
    name: &str,
) -> Answer {
    match carrier.carried {
        Carried::CreateFunctionCode => {
            let mut body = json!({
                "FunctionName": name,
                "Role": ROLE,
                "Runtime": "python3.12",
                "Handler": "lambda_function.lambda_handler",
            });
            body["Code"] = location.clone();
            control(router, "POST", "/2015-03-31/functions", &body).await
        }
        Carried::LayerVersionContent => {
            let mut body = json!({});
            body["Content"] = location.clone();
            control(
                router,
                "POST",
                &format!("/2018-10-31/layers/{name}/versions"),
                &body,
            )
            .await
        }
        Carried::UpdateFunctionCodeMembers => {
            control(
                router,
                "PUT",
                &format!("/2015-03-31/functions/{name}/code"),
                location,
            )
            .await
        }
    }
}

/// RULE: a bucket name ending in a dot satisfies no code location of this model, wherever that
/// location sits, and a name the expression accounts for is admitted.
#[tokio::test]
async fn a_bucket_name_with_a_trailing_dot_is_refused_wherever_the_location_sits() {
    let engine = std::sync::Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    given_function(&router, "code-location", HANDLER).await;

    // (case, the bucket name, whether the expression accounts for it). The names span what the
    // expression generalises over: dots inside the name, the hyphen and underscore it admits,
    // digits, and the trailing dot its look-around forbids — at the end of a name that is
    // otherwise admitted and of one that is nothing but a dot.
    let names: &[(&str, &str, bool)] = &[
        ("a plain name", "release-packages", true),
        ("a dotted name", "release.packages.eu", true),
        ("a name of digits and underscores", "release_2026", true),
        ("a trailing dot", "release-packages.", false),
        ("a dotted name with a trailing dot", "release.packages.", false),
        ("nothing but a dot", "...", false),
    ];
    for carrier in CARRIERS {
        for (case, bucket, admitted) in names {
            let location = json!({ "S3Bucket": bucket, "S3Key": "package.zip" });
            let answer = with_location(&router, carrier, &location, "code-location").await;
            let stated = message(&answer);
            if *admitted {
                // The location is admitted by the expression; what happens next is the
                // emulator's own Amazon S3 lookup, which is NOT a constraint refusal.
                assert!(
                    !stated.contains(&format!("at '{}'", carrier.bucket_path)),
                    "case {case:?} on {}: an admitted bucket name must draw no clause about \
                     the member, got {stated:?}",
                    carrier.case
                );
                continue;
            }
            assert_eq!(
                (answer.status, error_code(&answer)),
                (400, VALIDATION_EXCEPTION.to_string()),
                "case {case:?} on {}: expected 400 {VALIDATION_EXCEPTION}, got {}",
                carrier.case,
                answer.summary()
            );
            assert!(
                stated.contains(&format!("Value '{bucket}' at '{}'", carrier.bucket_path)),
                "case {case:?} on {}: expected the clause to quote the value at {:?}, got \
                 {stated:?}",
                carrier.case,
                carrier.bucket_path
            );
        }
    }

    // Nothing was created by any refused call: the layer holds exactly one version per bucket
    // name the expression ADMITTED, and none for the names it refused.
    let admitted_names = names.iter().filter(|(_, _, admitted)| *admitted).count();
    let read = control(
        &router,
        "GET",
        "/2018-10-31/layers/code-location/versions",
        &Value::Null,
    )
    .await;
    assert_eq!(
        read.json()
            .get("LayerVersions")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(admitted_names),
        "a refused publish must mint no layer version, so the layer holds one per admitted \
         bucket name ({admitted_names}), got {}",
        read.summary()
    );
}

/// RULE: the single-line class this service states is stated for the unanchored open expression
/// alone, so a key carrying a line terminator is refused by the request boundary's OWN walk —
/// whose engine matches the anchored spelling against no such value — with the clause at the
/// member, wherever the location sits.
#[tokio::test]
async fn an_object_key_spanning_lines_is_refused_by_the_boundarys_own_clause() {
    let engine = std::sync::Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    given_function(&router, "key-location", HANDLER).await;

    // (case, the key, whether the boundary's engine matches the member's expression against it).
    // That engine is the `regex` crate, whose `.` excludes the line FEED alone
    // (`service_common::unapplied_patterns` states this of it), so the anchored spelling admits
    // the other line terminators where the class this service states for the UNANCHORED one
    // admits none of them — which is exactly the difference the exclusion leaves standing.
    let keys: &[(&str, &str, bool)] = &[
        ("a plain key", "builds/package.zip", true),
        ("a key carrying a tab", "builds/a\tb.zip", true),
        ("a line feed inside the key", "builds/pack\nage.zip", false),
        ("a line feed ending the key", "builds/package.zip\n", false),
        ("a carriage return ending the key", "builds/package.zip\r", true),
        ("a line separator opening the key", "\u{2028}builds/package.zip", true),
    ];
    for carrier in CARRIERS {
        for (case, key, admitted) in keys {
            let location = json!({ "S3Bucket": "release-packages", "S3Key": key });
            let answer = with_location(&router, carrier, &location, "key-location").await;
            let stated = message(&answer);
            if *admitted {
                assert!(
                    !stated.contains(&format!("at '{}'", carrier.key_path)),
                    "case {case:?} on {}: an admitted key must draw no clause about the member, \
                     got {stated:?}",
                    carrier.case
                );
                continue;
            }
            assert_eq!(
                (answer.status, error_code(&answer)),
                (400, VALIDATION_EXCEPTION.to_string()),
                "case {case:?} on {}: expected 400 {VALIDATION_EXCEPTION}, got {}",
                carrier.case,
                answer.summary()
            );
            assert!(
                stated.contains(&format!("at '{}'", carrier.key_path)),
                "case {case:?} on {}: expected the clause at {:?}, got {stated:?}",
                carrier.case,
                carrier.key_path
            );
        }
    }
}
