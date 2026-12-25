// SPDX-License-Identifier: CC0-1.0

//! The rule a dedicated IP pool's NAME is held to, end to end over HTTP.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with this service
//! registered — so routing, deserialization, the handler and serialization are all
//! exercised.
//!
//! The rules these cases pin, each over a SET of names rather than one request:
//!
//! 1. `CreateDedicatedIpPool` creates a pool only under a name built of lower-case ASCII
//!    letters, digits, underscores and hyphens and no longer than the pool-name ceiling; any
//!    other name is refused `400 BadRequestException` stating the whole rule, and no pool is
//!    stored — neither the pool's own read nor the listing reports it;
//! 2. the names SES keeps for its own shared and default dedicated pools describe no pool of
//!    the account: a create under one is refused `400 BadRequestException` with the reserved
//!    sentence, and so is every call that ADDRESSES such a pool — its read, its delete and
//!    the write of its scaling attributes — while a neighbouring ordinary pool is unaffected.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_sesv2_simpleemailservice_v2::state::{
    invalid_pool_name, reserved_pool_name, MAX_POOL_NAME_LEN, RESERVED_POOL_NAMES,
};
use service_com_amazonaws_sesv2_simpleemailservice_v2::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// One answered request: the status, the error shape when there was one, and the body.
struct Reply {
    status: u16,
    error_type: Option<String>,
    body: Value,
}

impl Reply {
    /// The modelled error code the response names, or an empty string on success.
    ///
    /// restJson1 resolves the error shape from `x-amzn-errortype`; the JSON body's `__type`
    /// carries the same name, so either is read.
    fn error_code(&self) -> String {
        let raw = self
            .error_type
            .as_deref()
            .or_else(|| self.body.get("__type").and_then(Value::as_str))
            .unwrap_or_default();
        let name = raw.split('#').next_back().unwrap_or(raw);
        name.split(':').next().unwrap_or(name).to_string()
    }

    /// The `message` the refusal carries, or an empty string when it carries none.
    fn message(&self) -> String {
        self.body
            .get("message")
            .or_else(|| self.body.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// A string at `path` through the nested structures, or `""`.
    fn text_at(&self, path: &[&str]) -> String {
        let mut here = &self.body;
        for step in path {
            match here.get(step) {
                Some(next) => here = next,
                None => return String::new(),
            }
        }
        here.as_str().unwrap_or_default().to_string()
    }

    /// The pool names `ListDedicatedIpPools` reported; an absent list reads as empty.
    fn pool_names(&self) -> Vec<String> {
        self.body
            .get("DedicatedIpPools")
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .map(|row| row.as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// The emulated service behind its router.
struct Ses {
    router: MultiServiceRouter,
}

impl Ses {
    fn new() -> Self {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These cases exercise handler behaviour, not SigV4.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> Reply {
        let payload = match &body {
            Some(value) => bytes::Bytes::from(serde_json::to_vec(value).expect("serialize body")),
            None => bytes::Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://email.us-east-1.amazonaws.com{path}"))
            .header("host", "email.us-east-1.amazonaws.com")
            .header("content-type", "application/json")
            // The SigV4 credential scope is what routes the request to the `ses` signing
            // name; the signature itself is not checked here.
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIAEMULATOR0000000/20260101/us-east-1/ses/aws4_request, SignedHeaders=host, Signature=00",
            )
            .body(payload)
            .expect("build request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply {
            status,
            error_type,
            body,
        }
    }

    async fn create_pool(&self, body: Value) -> Reply {
        self.call("POST", "/v2/email/dedicated-ip-pools", Some(body))
            .await
    }

    async fn get_pool(&self, pool_name: &str) -> Reply {
        self.call(
            "GET",
            &format!("/v2/email/dedicated-ip-pools/{pool_name}"),
            None,
        )
        .await
    }

    async fn delete_pool(&self, pool_name: &str) -> Reply {
        self.call(
            "DELETE",
            &format!("/v2/email/dedicated-ip-pools/{pool_name}"),
            None,
        )
        .await
    }

    async fn put_scaling(&self, pool_name: &str, scaling_mode: &str) -> Reply {
        self.call(
            "PUT",
            &format!("/v2/email/dedicated-ip-pools/{pool_name}/scaling"),
            Some(json!({ "ScalingMode": scaling_mode })),
        )
        .await
    }

    async fn list_pools(&self) -> Reply {
        self.call("GET", "/v2/email/dedicated-ip-pools", None).await
    }
}

/// One name a create was attempted under, and whether the rule admits it.
struct Row {
    case: &'static str,
    pool_name: String,
    /// The refusal the create must answer, or `None` for a name a pool is created under.
    refusal: Option<String>,
}

#[tokio::test]
async fn only_a_name_the_pool_name_rule_admits_creates_a_pool() {
    let ses = Ses::new();
    let at_the_ceiling = "a".repeat(MAX_POOL_NAME_LEN);
    let past_the_ceiling = "a".repeat(MAX_POOL_NAME_LEN + 1);
    let rows = vec![
        Row {
            case: "a one-character name",
            pool_name: "p".to_string(),
            refusal: None,
        },
        Row {
            case: "lower-case letters and digits",
            pool_name: "pool2026".to_string(),
            refusal: None,
        },
        Row {
            case: "the underscore the rule admits",
            pool_name: "marketing_pool".to_string(),
            refusal: None,
        },
        Row {
            case: "the hyphen the rule admits",
            pool_name: "marketing-pool".to_string(),
            refusal: None,
        },
        Row {
            case: "a name at the length ceiling",
            pool_name: at_the_ceiling.clone(),
            refusal: None,
        },
        Row {
            case: "a name one character past the ceiling",
            pool_name: past_the_ceiling.clone(),
            refusal: Some(invalid_pool_name()),
        },
        Row {
            case: "an upper-case letter in an otherwise legal name",
            pool_name: "Marketing-pool".to_string(),
            refusal: Some(invalid_pool_name()),
        },
        Row {
            case: "a name in upper case throughout",
            pool_name: "MARKETING".to_string(),
            refusal: Some(invalid_pool_name()),
        },
        Row {
            case: "a period, which the rule does not admit",
            pool_name: "marketing.pool".to_string(),
            refusal: Some(invalid_pool_name()),
        },
        Row {
            case: "a space, which the rule does not admit",
            pool_name: "marketing pool".to_string(),
            refusal: Some(invalid_pool_name()),
        },
        Row {
            case: "a non-ASCII letter, which the rule does not admit",
            pool_name: "pöol".to_string(),
            refusal: Some(invalid_pool_name()),
        },
        Row {
            case: "a name carrying no character at all",
            pool_name: String::new(),
            refusal: Some(invalid_pool_name()),
        },
    ];

    let mut created: Vec<String> = Vec::new();
    for row in &rows {
        let case = row.case;
        let name = &row.pool_name;
        let reply = ses.create_pool(json!({ "PoolName": name })).await;
        match &row.refusal {
            None => {
                assert_eq!(
                    (reply.status, reply.error_code().as_str()),
                    (200, ""),
                    "case {case:?}: expected the create of {name:?} to be accepted, got {} {:?}",
                    reply.status,
                    reply.body
                );
                // The round trip: the pool's own read reports the stored pool.
                let read = ses.get_pool(name).await;
                assert_eq!(
                    (read.status, read.text_at(&["DedicatedIpPool", "PoolName"])),
                    (200, name.clone()),
                    "case {case:?}: expected the stored pool {name:?}, got {} {:?}",
                    read.status,
                    read.body
                );
                created.push(name.clone());
            }
            Some(expected) => {
                assert_eq!(
                    (reply.status, reply.error_code(), reply.message()),
                    (400, "BadRequestException".to_string(), expected.clone()),
                    "case {case:?}: expected 400 BadRequestException {expected:?} for {name:?}, \
                     got {} {:?}",
                    reply.status,
                    reply.body
                );
                // Nothing is stored under a refused name, which the listing below is what
                // reports: a name the rule does not admit cannot always be spelled in the
                // pool read's own path.
            }
        }
    }

    // Exactly the accepted names are what the listing reports.
    let mut expected = created.clone();
    expected.sort();
    let listed = ses.list_pools().await;
    assert_eq!(
        (listed.status, listed.pool_names()),
        (200, expected.clone()),
        "case the whole listing: expected exactly the accepted names {expected:?}, got {} {:?}",
        listed.status,
        listed.body
    );
}

#[tokio::test]
async fn a_reserved_pool_name_is_neither_created_nor_addressable() {
    let ses = Ses::new();
    // A neighbouring ordinary pool, created in the same account, which the reserved-name
    // refusals must leave alone.
    let neighbour = "ordinary-pool";
    assert_eq!(
        ses.create_pool(json!({"PoolName": neighbour, "ScalingMode": "MANAGED"}))
            .await
            .status,
        200,
        "case the neighbouring pool: expected its create to be accepted"
    );

    for reserved in RESERVED_POOL_NAMES {
        let expected = (
            400,
            "BadRequestException".to_string(),
            reserved_pool_name(),
        );

        // The create: the name describes a pool SES runs, so no pool of the account is
        // created under it.
        let created = ses.create_pool(json!({ "PoolName": reserved })).await;
        assert_eq!(
            (created.status, created.error_code(), created.message()),
            expected.clone(),
            "case create {reserved:?}: expected {expected:?}, got {} {:?}",
            created.status,
            created.body
        );

        // Every call that ADDRESSES the pool answers the same refusal rather than the 404 a
        // name the account holds no pool under gets.
        for (call, reply) in [
            ("read", ses.get_pool(reserved).await),
            ("delete", ses.delete_pool(reserved).await),
            ("scaling write", ses.put_scaling(reserved, "MANAGED").await),
        ] {
            assert_eq!(
                (reply.status, reply.error_code(), reply.message()),
                expected.clone(),
                "case {call} {reserved:?}: expected {expected:?}, got {} {:?}",
                reply.status,
                reply.body
            );
        }

        // The refused name is in no listing either.
        let listed = ses.list_pools().await;
        assert_eq!(
            (listed.status, listed.pool_names()),
            (200, vec![neighbour.to_string()]),
            "case listing after {reserved:?}: expected only the neighbouring pool, got {} {:?}",
            listed.status,
            listed.body
        );
    }

    // The neighbouring pool reads back with its own scaling mode, untouched by any of the
    // refusals above.
    let read = ses.get_pool(neighbour).await;
    assert_eq!(
        (
            read.status,
            read.text_at(&["DedicatedIpPool", "PoolName"]),
            read.text_at(&["DedicatedIpPool", "ScalingMode"]),
        ),
        (200, neighbour.to_string(), "MANAGED".to_string()),
        "case the neighbouring pool: expected it to read back as created, got {} {:?}",
        read.status,
        read.body
    );
}
