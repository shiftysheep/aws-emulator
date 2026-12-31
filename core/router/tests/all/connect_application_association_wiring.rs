// SPDX-License-Identifier: CC0-1.0

//! What an Amazon Connect `APPLICATION` integration association DOES for the Amazon
//! AppIntegrations application it points at, across the two services that own the two halves of
//! it.
//!
//! RULE: **an `IntegrationArn` naming an AppIntegrations application is resolved with that
//! service before Amazon Connect associates anything, and an application it holds becomes one
//! that service reports as held by Amazon Connect.** Three things are that one fact:
//!
//! * an application AppIntegrations holds is associated: the create answers a minted
//!   `IntegrationAssociationId`, and `ListApplicationAssociations` of that application then
//!   reports one `ApplicationAssociationSummary` per holder, each naming the application and
//!   carrying Amazon Connect's own service principal as its `ClientId`;
//! * while such an association stands, `DeleteApplication` of that application is refused as an
//!   invalid request, and removing the integration association takes the record back out again —
//!   after which the application deletes;
//! * an `IntegrationArn` AppIntegrations answers no application for — one naming an application
//!   that was deleted, or one this account never held — is refused 400
//!   `InvalidRequestException`, in the sentence Amazon Connect words for an ARN it could not
//!   validate, which quotes AppIntegrations' own not-found answer, the status and error code it
//!   answered under, and the id of that one lookup; the instance is left holding nothing.
//!
//! The rows span what the rule generalises over: which identifier form the application is read
//! back by (the `Id` it minted and the `Arn` built from it), how many instances hold one
//! application, and how an `IntegrationArn` comes to name no application.
//!
//! Two crates have to agree for any of it to hold, so the suite lives here: a crate-local test
//! can only ever see one side of it.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for.
const REGION: &str = "us-east-1";

/// The `ClientId` AppIntegrations reports for an association Amazon Connect made: that service's
/// own principal. Spelled out here rather than imported from either crate, so a wrong constant in
/// the implementation cannot make this suite pass.
const CONNECT_PRINCIPAL: &str = "connect.amazonaws.com";

/// The name AppIntegrations is reported under inside the wrapped lookup failure, and the status
/// and code it answers for a resource it does not hold. Spelled out here for the same reason.
const APP_INTEGRATIONS_SERVICE: &str = "AmazonAppIntegrationService";
const LOOKUP_STATUS: u16 = 404;
const LOOKUP_CODE: &str = "ResourceNotFoundException";

/// The whole emulator over one engine, exactly as `core/router/src/lib.rs` assembles it for the
/// binary, so Connect's in-process hops reach this very AppIntegrations.
fn router() -> MultiServiceRouter {
    let engine = aws_emulator_router::new_engine();
    let mut router = aws_emulator_router::build_router(std::sync::Arc::clone(&engine));
    // The suite exercises the two services, not SigV4: each call carries a credential scope so
    // the router can name the service it addresses.
    router.set_request_authentication(false);
    router
}

/// A SigV4 `Authorization` whose credential scope names `signing_name`, which is what routes the
/// request and what a handler reads its Region from.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host, Signature=0000"
    )
}

/// One answered request: its HTTP status, the error code `x-amzn-errortype` names (empty on a
/// success) and the parsed JSON body.
struct Answered {
    status: u16,
    error_code: String,
    body: Value,
}

impl Answered {
    /// The `message` an error body carries, whichever casing the envelope used.
    fn message(&self) -> String {
        self.body
            .get("Message")
            .or_else(|| self.body.get("message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// One REST call (`restJson1`) to the service whose signing name is `signing_name`.
async fn rest(
    router: &MultiServiceRouter,
    signing_name: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> Answered {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let builder = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{uri}"))
        .header("host", &host)
        .header("authorization", authorization(signing_name));
    let request = match body {
        Some(body) => builder
            .header("content-type", "application/json")
            .body(Bytes::from(body.to_string())),
        None => builder.body(Bytes::new()),
    }
    .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_code = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    Answered {
        status,
        error_code,
        body,
    }
}

/// Whether `value` has the `8-4-4-4-12` lowercase-hexadecimal shape a minted id carries.
fn looks_like_a_uuid(value: &str) -> bool {
    let groups: Vec<&str> = value.split('-').collect();
    groups.len() == 5
        && [8, 4, 4, 4, 12]
            .iter()
            .zip(&groups)
            .all(|(width, group)| {
                group.len() == *width
                    && group
                        .chars()
                        .all(|character| character.is_ascii_hexdigit() && !character.is_uppercase())
            })
}

/// A `@httpLabel` carries ONE path segment, so the `:` and `/` inside an ARN travel escaped or
/// the request addresses another route.
fn label(identifier: &str) -> String {
    identifier.replace('%', "%25").replace(':', "%3A").replace('/', "%2F")
}

/// `CreateApplication` on AppIntegrations, handing back the `(Id, Arn)` it minted.
async fn create_application(router: &MultiServiceRouter, case: &str, name: &str) -> (String, String) {
    let created = rest(
        router,
        "app-integrations",
        "POST",
        "/applications",
        Some(json!({
            "Name": name,
            "Namespace": name,
            "ApplicationSourceConfig": { "ExternalUrlConfig": { "AccessUrl": "https://example.com/held" } },
        })),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: setup CreateApplication({name}) got {} {}",
        created.status, created.body
    );
    let read = |member: &str| {
        created.body[member]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the create reports {member}, got {}",
                    created.body
                )
            })
            .to_string()
    };
    (read("Id"), read("Arn"))
}

/// `CreateInstance` on Amazon Connect, handing back the instance's id.
async fn create_instance(router: &MultiServiceRouter, case: &str, alias: &str) -> String {
    let created = rest(
        router,
        "connect",
        "PUT",
        "/instance",
        Some(json!({
            "IdentityManagementType": "CONNECT_MANAGED",
            "InstanceAlias": alias,
            "InboundCallsEnabled": false,
            "OutboundCallsEnabled": false,
        })),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: setup CreateInstance({alias}) got {} {}",
        created.status, created.body
    );
    created.body["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the create reports an Id, got {}", created.body))
        .to_string()
}

/// `CreateIntegrationAssociation` of the `APPLICATION` type on `instance_id`.
async fn associate(
    router: &MultiServiceRouter,
    instance_id: &str,
    integration_arn: &str,
) -> Answered {
    rest(
        router,
        "connect",
        "PUT",
        &format!("/instance/{instance_id}/integration-associations"),
        Some(json!({
            "IntegrationType": "APPLICATION",
            "IntegrationArn": integration_arn,
        })),
    )
    .await
}

/// The associations AppIntegrations reports for the application `identifier` names.
async fn application_associations(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
) -> Vec<Value> {
    let listed = rest(
        router,
        "app-integrations",
        "GET",
        &format!("/applications/{}/associations", label(identifier)),
        None,
    )
    .await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: ListApplicationAssociations({identifier}) got {} {}",
        listed.status, listed.body
    );
    listed.body["ApplicationAssociations"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The integration associations Amazon Connect reports for `instance_id`.
async fn integration_associations(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
) -> Vec<Value> {
    let listed = rest(
        router,
        "connect",
        "GET",
        &format!("/instance/{instance_id}/integration-associations"),
        None,
    )
    .await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: ListIntegrationAssociations({instance_id}) got {} {}",
        listed.status, listed.body
    );
    listed.body["IntegrationAssociationSummaryList"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// `DeleteApplication` on AppIntegrations, by the identifier a row reads it back by.
async fn delete_application(router: &MultiServiceRouter, identifier: &str) -> Answered {
    rest(
        router,
        "app-integrations",
        "DELETE",
        &format!("/applications/{}", label(identifier)),
        None,
    )
    .await
}

/// One row: how the application is read back, and how many instances hold it.
struct Row {
    case: &'static str,
    /// The application's name, which is also the alias prefix of the instances holding it.
    application: &'static str,
    /// Whether the row addresses the application by the `Arn` it minted rather than by the `Id`.
    by_arn: bool,
    /// How many instances associate the one application.
    holders: usize,
}

/// RULE: an `APPLICATION` association of an application AppIntegrations holds is that
/// application being used by Amazon Connect — one association record per holding instance, each
/// reported with Amazon Connect's own principal — and while one stands the application is not
/// deletable.
#[tokio::test]
async fn an_application_association_is_reported_by_the_service_that_owns_the_application() {
    let rows = [
        Row {
            case: "one instance, read back by the application's Id",
            application: "held-by-one",
            by_arn: false,
            holders: 1,
        },
        Row {
            case: "two instances, read back by the application's Arn",
            application: "held-by-two",
            by_arn: true,
            holders: 2,
        },
    ];

    for row in rows {
        let router = router();
        let (application_id, application_arn) =
            create_application(&router, row.case, row.application).await;
        let identifier = match row.by_arn {
            true => application_arn.clone(),
            false => application_id.clone(),
        };

        // Nothing has associated the application yet, so whatever is reported below came from
        // the associations.
        assert!(
            application_associations(&router, row.case, &identifier)
                .await
                .is_empty(),
            "case {:?}: a fresh application has no association",
            row.case
        );

        let mut held: Vec<(String, String)> = Vec::new();
        for holder in 0..row.holders {
            let instance_id =
                create_instance(&router, row.case, &format!("{}-{holder}", row.application)).await;
            let created = associate(&router, &instance_id, &application_arn).await;
            assert_eq!(
                created.status, 200,
                "case {:?}: CreateIntegrationAssociation for holder {holder} got {} {}",
                row.case, created.status, created.body
            );
            let association_id = created.body["IntegrationAssociationId"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {:?}: expected an id, got {}", row.case, created.body)
                })
                .to_string();
            assert!(
                looks_like_a_uuid(&association_id),
                "case {:?}: expected a minted identifier, got {association_id:?}",
                row.case
            );
            held.push((instance_id, association_id));
        }

        // What AppIntegrations now reports for the application: one summary per holder, each
        // naming the application and the client that holds it.
        let associations = application_associations(&router, row.case, &identifier).await;
        assert_eq!(
            associations.len(),
            row.holders,
            "case {:?}: expected one association per holding instance, got {associations:?}",
            row.case
        );
        for association in &associations {
            assert_eq!(
                association["ClientId"],
                json!(CONNECT_PRINCIPAL),
                "case {:?}: the client that associated the application, got {association}",
                row.case
            );
            assert_eq!(
                association["ApplicationArn"],
                json!(application_arn),
                "case {:?}: the association names its application, got {association}",
                row.case
            );
            let arn = association["ApplicationAssociationArn"]
                .as_str()
                .unwrap_or_default();
            assert!(
                arn.contains(&format!("application-association/{application_id}/")),
                "case {:?}: the association's own ARN hangs off the application, got \
                 {association}",
                row.case
            );
        }
        let mut arns: Vec<String> = associations
            .iter()
            .map(|association| association["ApplicationAssociationArn"].to_string())
            .collect();
        arns.sort();
        arns.dedup();
        assert_eq!(
            arns.len(),
            row.holders,
            "case {:?}: each holder's association is one of its own, got {associations:?}",
            row.case
        );

        // While an association stands, the application is not deletable.
        let refused = delete_application(&router, &identifier).await;
        assert_eq!(
            (refused.status, refused.error_code.as_str()),
            (400, "InvalidRequestException"),
            "case {:?}: expected a refused DeleteApplication, got {} {:?} {}",
            row.case,
            refused.status,
            refused.error_code,
            refused.body
        );
        assert_eq!(
            refused.message(),
            format!(
                "Failed to delete Application with name: {}. An Application with \
                 ApplicationAssociations cannot be deleted.",
                row.application
            ),
            "case {:?}: the refusal's wording, got {}",
            row.case,
            refused.body
        );

        // Each instance stops using the application in turn: its association goes, the others
        // stand, and the application stays undeletable until the last is gone.
        for (removed, (instance_id, association_id)) in held.iter().enumerate() {
            let deleted = rest(
                &router,
                "connect",
                "DELETE",
                &format!("/instance/{instance_id}/integration-associations/{association_id}"),
                None,
            )
            .await;
            assert_eq!(
                deleted.status, 200,
                "case {:?}: DeleteIntegrationAssociation got {} {}",
                row.case, deleted.status, deleted.body
            );
            let left = application_associations(&router, row.case, &identifier).await;
            assert_eq!(
                left.len(),
                row.holders - removed - 1,
                "case {:?}: expected the other holders' associations to stand, got {left:?}",
                row.case
            );
        }

        // Nothing holds it now, so the delete the association refused is served.
        let deleted = delete_application(&router, &identifier).await;
        assert_eq!(
            deleted.status, 200,
            "case {:?}: expected the unheld application to delete, got {} {}",
            row.case, deleted.status, deleted.body
        );
    }
}

/// RULE: an `IntegrationArn` the owning service answers no application for is refused as an
/// invalid request, quoting that service's own answer, and the instance is left holding nothing.
#[tokio::test]
async fn an_application_integration_arn_naming_no_application_is_refused() {
    let router = router();
    let instance_id = create_instance(&router, "the refusals", "dangling-links").await;

    // One application created and then DELETED, so its ARN is one AppIntegrations really minted
    // and really no longer holds.
    let (_, deleted_arn) = create_application(&router, "a deleted application", "deleted-app").await;
    let deleted = delete_application(&router, &deleted_arn).await;
    assert_eq!(
        deleted.status, 200,
        "setup DeleteApplication got {} {}",
        deleted.status, deleted.body
    );

    let cases: Vec<(&str, String)> = vec![
        ("a deleted application's ARN", deleted_arn),
        (
            "an application ARN this account never minted",
            "arn:aws:app-integrations:us-east-1:000000000000:application/\
             11111111-2222-3333-4444-555555555555"
                .to_string(),
        ),
        (
            "an application ARN of another Region",
            "arn:aws:app-integrations:eu-west-2:000000000000:application/\
             99999999-8888-7777-6666-555555555555"
                .to_string(),
        ),
    ];

    for (case, integration_arn) in cases {
        let refused = associate(&router, &instance_id, &integration_arn).await;
        assert_eq!(
            (refused.status, refused.error_code.as_str()),
            (400, "InvalidRequestException"),
            "case {case:?}: expected HTTP 400 InvalidRequestException, got {} {:?} {}",
            refused.status,
            refused.error_code,
            refused.body
        );
        // The wrapped sentence: Amazon Connect's own opening, AppIntegrations' own answer for
        // that identifier, and the envelope naming the service, the status, the code and the id
        // of that one lookup — which is a fresh UUID, so only its SHAPE is asserted.
        let message = refused.message();
        let opening = format!(
            "Unable to validate IntegrationArn: {integration_arn} due to exception: Could not \
             find Application with identifier: {integration_arn}. (Service: \
             {APP_INTEGRATIONS_SERVICE}; Status Code: {LOOKUP_STATUS}; Error Code: \
             {LOOKUP_CODE}; Request ID: "
        );
        assert!(
            message.starts_with(&opening) && message.ends_with("; Proxy: null)"),
            "case {case:?}: expected {opening:?}<id>\"; Proxy: null)\", got {message:?}"
        );
        let lookup_id = message
            .strip_prefix(&opening)
            .and_then(|rest| rest.strip_suffix("; Proxy: null)"))
            .unwrap_or_default();
        assert!(
            looks_like_a_uuid(lookup_id),
            "case {case:?}: expected the lookup's own id, got {lookup_id:?}"
        );
        // Nothing was minted for the refused request.
        assert!(
            refused.body.get("IntegrationAssociationId").is_none(),
            "case {case:?}: expected no association to be reported, got {}",
            refused.body
        );
        assert!(
            integration_associations(&router, case, &instance_id)
                .await
                .is_empty(),
            "case {case:?}: expected the instance to hold no association"
        );
    }

    // Two refusals of ONE ARN name two different lookups: the id is that call's own.
    let arn = "arn:aws:app-integrations:us-east-1:000000000000:application/\
               11111111-2222-3333-4444-555555555555";
    let first = associate(&router, &instance_id, arn).await.message();
    let again = associate(&router, &instance_id, arn).await.message();
    assert_ne!(
        first, again,
        "case {:?}: expected each refusal to name its own lookup, got {first:?} twice",
        "the same ARN refused twice"
    );
}
