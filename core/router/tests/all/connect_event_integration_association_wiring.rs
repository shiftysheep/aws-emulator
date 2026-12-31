// SPDX-License-Identifier: CC0-1.0

//! What an Amazon Connect `EVENT` integration association DOES for the Amazon AppIntegrations
//! event integration it points at, across the three services that own the three halves of it.
//!
//! RULE: **an integration association whose `IntegrationArn` names an AppIntegrations event
//! integration is the client side of that integration being USED, so creating one puts the
//! association in the service that owns it and the rule that association runs on on the
//! integration's own bus, and deleting it takes both down again.** Three things are that one
//! fact:
//!
//! * Amazon Connect serves the create on the modelled request alone — `SourceApplicationUrl`,
//!   `SourceApplicationName` and `SourceType` are OPTIONAL members, so an association naming
//!   its source by `SourceType` alone, or naming none of the three, is accepted and answers a
//!   minted `IntegrationAssociationId`;
//! * AppIntegrations reports ONE `EventIntegrationAssociation` of that integration, with Amazon
//!   Connect's own service principal as its `ClientId`, the associated instance under
//!   `ClientAssociationMetadata`, and the EventBridge rule it runs on as its
//!   `EventBridgeRuleName` — and while it holds one, `DeleteEventIntegration` of that
//!   integration is refused;
//! * EventBridge holds that rule on the integration's own bus, `ENABLED`, selecting exactly the
//!   integration's own event source, and reporting AppIntegrations' service principal as its
//!   `ManagedBy`, because the service wrote it and not the customer.
//!
//! The rows span what the rule generalises over: the integration's event SOURCE, the BUS it
//! names (a bus the account created and the account's default one), and which of the optional
//! source members the association's request carries (one of them, and none at all).
//!
//! Three crates have to agree for any of it to hold, so the suite lives here: a crate-local
//! test can only ever see one side of it.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for.
const REGION: &str = "us-east-1";

/// The `ClientId` AppIntegrations reports for an association Amazon Connect made: that
/// service's own principal. Spelled out here rather than imported from either crate, so a wrong
/// constant in the implementation cannot make this suite pass.
const CONNECT_PRINCIPAL: &str = "connect.amazonaws.com";

/// The `ManagedBy` EventBridge reports for the rule such an association runs on: the principal
/// of the service that wrote it. Spelled out here for the same reason.
const APP_INTEGRATIONS_PRINCIPAL: &str = "app-integrations.amazonaws.com";

/// The prefix AWS names that rule with, and the key the association's metadata names the
/// instance under. Spelled out here for the same reason.
const MANAGED_RULE_PREFIX: &str = "ManagedRule-";
const INSTANCE_ID_METADATA_KEY: &str = "instanceId";

/// The whole emulator over one engine, exactly as `core/router/src/lib.rs` assembles it for the
/// binary, so Connect's in-process hops reach this very AppIntegrations and this very
/// EventBridge.
fn router() -> MultiServiceRouter {
    let engine = aws_emulator_router::new_engine();
    let mut router = aws_emulator_router::build_router(std::sync::Arc::clone(&engine));
    // The suite exercises the three services, not SigV4: each call carries a credential scope
    // so the router can name the service it addresses.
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

/// Send one request and read the answer.
async fn answered(router: &MultiServiceRouter, request: http::Request<Bytes>) -> Answered {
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
    answered(router, request).await
}

/// One EventBridge call (`awsJson1_1`, `POST /` with `X-Amz-Target: AWSEvents.<Operation>`).
async fn events(router: &MultiServiceRouter, operation: &str, body: Value) -> Answered {
    let host = format!("events.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", &host)
        .header("authorization", authorization("events"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AWSEvents.{operation}"))
        .body(Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    answered(router, request).await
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

/// `CreateEventBus` on EventBridge, for a row naming a bus the account creates itself.
async fn create_event_bus(router: &MultiServiceRouter, case: &str, name: &str) {
    let created = events(router, "CreateEventBus", json!({ "Name": name })).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: setup CreateEventBus({name}) got {} {}",
        created.status, created.body
    );
}

/// `CreateEventIntegration` on AppIntegrations, handing back the ARN it minted.
async fn create_event_integration(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    source: &str,
    bus: &str,
) -> String {
    let created = rest(
        router,
        "app-integrations",
        "POST",
        "/eventIntegrations",
        Some(json!({
            "Name": name,
            "Description": "the integration this suite associates",
            "EventFilter": { "Source": source },
            "EventBridgeBus": bus,
        })),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: setup CreateEventIntegration({name}) got {} {}",
        created.status, created.body
    );
    created.body["EventIntegrationArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the create reports an ARN, got {}", created.body))
        .to_string()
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

/// `CreateIntegrationAssociation` of the `EVENT` type on `instance_id`, carrying `source_type`
/// where the row names one and NEITHER of the external application's members.
async fn associate(
    router: &MultiServiceRouter,
    instance_id: &str,
    integration_arn: &str,
    source_type: Option<&str>,
) -> Answered {
    let mut body = json!({
        "IntegrationType": "EVENT",
        "IntegrationArn": integration_arn,
    });
    if let Some(source_type) = source_type {
        body["SourceType"] = json!(source_type);
    }
    rest(
        router,
        "connect",
        "PUT",
        &format!("/instance/{instance_id}/integration-associations"),
        Some(body),
    )
    .await
}

/// The associations AppIntegrations reports for the event integration `name`.
async fn event_integration_associations(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
) -> Vec<Value> {
    let listed = rest(
        router,
        "app-integrations",
        "GET",
        &format!("/eventIntegrations/{name}/associations"),
        None,
    )
    .await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: ListEventIntegrationAssociations({name}) got {} {}",
        listed.status, listed.body
    );
    listed.body["EventIntegrationAssociations"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The rules EventBridge reports on `bus`.
async fn rules_on(router: &MultiServiceRouter, case: &str, bus: &str) -> Vec<Value> {
    let listed = events(router, "ListRules", json!({ "EventBusName": bus })).await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: ListRules({bus}) got {} {}",
        listed.status, listed.body
    );
    listed.body["Rules"].as_array().cloned().unwrap_or_default()
}

/// `DeleteEventIntegration` on AppIntegrations.
async fn delete_event_integration(router: &MultiServiceRouter, name: &str) -> Answered {
    rest(
        router,
        "app-integrations",
        "DELETE",
        &format!("/eventIntegrations/{name}"),
        None,
    )
    .await
}

/// One row: the integration this suite associates, and the request that associates it.
struct Row {
    case: &'static str,
    /// The event integration's name, which is also its identity in that API.
    integration: &'static str,
    /// The `EventFilter.Source` it names, which the rule's pattern must select.
    source: &'static str,
    /// The `EventBridgeBus` it names, which the rule must be written on.
    bus: &'static str,
    /// Whether the association's request names a `SourceType`, and which.
    source_type: Option<&'static str>,
}

/// RULE: an `EVENT` association of an AppIntegrations event integration is served on the
/// modelled request alone, and what it puts in place is the association that service holds and
/// the managed rule EventBridge holds for it on the integration's own bus.
#[tokio::test]
async fn an_event_association_is_the_integrations_association_and_its_managed_rule() {
    let rows = [
        Row {
            case: "a custom bus, the Cases source, SourceType alone",
            integration: "cases-events",
            source: "aws.cases",
            bus: "cases-bus",
            source_type: Some("CASES"),
        },
        Row {
            case: "the account's default bus, a partner source, no Source member at all",
            integration: "partner-events",
            source: "aws.partner/example.com/1234/events",
            bus: "default",
            source_type: None,
        },
    ];

    for row in rows {
        let router = router();
        if row.bus != "default" {
            create_event_bus(&router, row.case, row.bus).await;
        }
        let integration_arn =
            create_event_integration(&router, row.case, row.integration, row.source, row.bus).await;
        let instance_id = create_instance(&router, row.case, row.integration).await;

        // Nothing has associated the integration yet, so whatever is reported below came from
        // the association.
        assert!(
            event_integration_associations(&router, row.case, row.integration)
                .await
                .is_empty(),
            "case {:?}: a fresh integration has no association",
            row.case
        );
        assert!(
            rules_on(&router, row.case, row.bus).await.is_empty(),
            "case {:?}: a fresh bus carries no rule",
            row.case
        );

        // The create: no `SourceApplicationUrl` and no `SourceApplicationName`, which the model
        // marks optional.
        let created = associate(&router, &instance_id, &integration_arn, row.source_type).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: CreateIntegrationAssociation got {} {}",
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

        // The association AppIntegrations now holds for the integration.
        let associations = event_integration_associations(&router, row.case, row.integration).await;
        assert_eq!(
            associations.len(),
            1,
            "case {:?}: expected one association of the integration, got {associations:?}",
            row.case
        );
        let association = &associations[0];
        assert_eq!(
            association["EventIntegrationName"],
            json!(row.integration),
            "case {:?}: the association names its integration, got {association}",
            row.case
        );
        assert_eq!(
            association["ClientId"],
            json!(CONNECT_PRINCIPAL),
            "case {:?}: the client that associated it, got {association}",
            row.case
        );
        assert_eq!(
            association["ClientAssociationMetadata"],
            json!({ INSTANCE_ID_METADATA_KEY: instance_id }),
            "case {:?}: the client's own resource behind the association, got {association}",
            row.case
        );
        let rule_name = association["EventBridgeRuleName"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the association names its rule, got {association}",
                    row.case
                )
            })
            .to_string();
        let minted = rule_name.strip_prefix(MANAGED_RULE_PREFIX).unwrap_or_default();
        assert!(
            looks_like_a_uuid(minted),
            "case {:?}: expected a {MANAGED_RULE_PREFIX}<uuid> rule name, got {rule_name:?}",
            row.case
        );

        // The rule EventBridge holds for it, on the integration's own bus.
        let rules = rules_on(&router, row.case, row.bus).await;
        assert_eq!(
            rules.len(),
            1,
            "case {:?}: expected exactly the association's rule on {}, got {rules:?}",
            row.case,
            row.bus
        );
        let rule = &rules[0];
        assert_eq!(
            rule["Name"],
            json!(rule_name),
            "case {:?}: the rule the association names, got {rule}",
            row.case
        );
        assert_eq!(
            rule["State"],
            json!("ENABLED"),
            "case {:?}: an association in place is matching events, got {rule}",
            row.case
        );
        assert_eq!(
            rule["ManagedBy"],
            json!(APP_INTEGRATIONS_PRINCIPAL),
            "case {:?}: the service that wrote the rule, got {rule}",
            row.case
        );
        let pattern: Value = serde_json::from_str(rule["EventPattern"].as_str().unwrap_or_default())
            .unwrap_or_else(|_| panic!("case {:?}: the rule carries a pattern, got {rule}", row.case));
        assert_eq!(
            pattern,
            json!({ "source": [row.source] }),
            "case {:?}: the pattern selects the integration's own source, got {pattern}",
            row.case
        );

        // While the association stands, the integration is not deletable.
        let refused = delete_event_integration(&router, row.integration).await;
        assert_eq!(
            refused.status, 400,
            "case {:?}: expected HTTP 400 for a delete of an associated integration, got {} {}",
            row.case, refused.status, refused.body
        );
        assert_eq!(
            refused.error_code, "InvalidRequestException",
            "case {:?}: expected InvalidRequestException, got {:?} {}",
            row.case, refused.error_code, refused.body
        );
        assert_eq!(
            refused.message(),
            format!(
                "Failed to delete EventIntegration with name: {}. An EventIntegration with \
                 EventIntegrationAssociations cannot be deleted.",
                row.integration
            ),
            "case {:?}: the refusal's wording, got {}",
            row.case,
            refused.body
        );

        // Removing the integration association takes both halves down again, and the
        // integration is deletable afterwards.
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
        assert!(
            event_integration_associations(&router, row.case, row.integration)
                .await
                .is_empty(),
            "case {:?}: the association is gone from the integration",
            row.case
        );
        assert!(
            rules_on(&router, row.case, row.bus).await.is_empty(),
            "case {:?}: the rule the association ran on is gone from {}",
            row.case,
            row.bus
        );
        let deleted = delete_event_integration(&router, row.integration).await;
        assert_eq!(
            deleted.status, 200,
            "case {:?}: expected the unassociated integration to delete, got {} {}",
            row.case, deleted.status, deleted.body
        );
    }
}

/// RULE: the association is per CLIENT RESOURCE, so two instances using one integration are two
/// associations of it with two rules of their own — and removing one leaves the other standing,
/// which keeps the integration undeletable until the last is gone.
#[tokio::test]
async fn each_instance_using_one_integration_is_its_own_association() {
    let router = router();
    let case = "two instances on one integration";
    let bus = "shared-bus";
    let integration = "shared-events";
    create_event_bus(&router, case, bus).await;
    let integration_arn =
        create_event_integration(&router, case, integration, "aws.cases", bus).await;

    let mut associated: Vec<(String, String)> = Vec::new();
    for alias in ["first-instance", "second-instance"] {
        let instance_id = create_instance(&router, case, alias).await;
        let created = associate(&router, &instance_id, &integration_arn, Some("CASES")).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateIntegrationAssociation for {alias} got {} {}",
            created.status, created.body
        );
        associated.push((
            instance_id,
            created.body["IntegrationAssociationId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected an id, got {}", created.body))
                .to_string(),
        ));
    }

    let associations = event_integration_associations(&router, case, integration).await;
    assert_eq!(
        associations.len(),
        2,
        "case {case:?}: expected one association per instance, got {associations:?}"
    );
    let mut instances: Vec<String> = associations
        .iter()
        .map(|association| association["ClientAssociationMetadata"][INSTANCE_ID_METADATA_KEY].to_string())
        .collect();
    instances.sort();
    let mut expected: Vec<String> = associated
        .iter()
        .map(|(instance_id, _)| json!(instance_id).to_string())
        .collect();
    expected.sort();
    assert_eq!(
        instances, expected,
        "case {case:?}: each association names the instance it was made for, got \
         {associations:?}"
    );
    let mut rule_names: Vec<String> = associations
        .iter()
        .map(|association| association["EventBridgeRuleName"].to_string())
        .collect();
    rule_names.sort();
    rule_names.dedup();
    assert_eq!(
        rule_names.len(),
        2,
        "case {case:?}: each association runs on a rule of its own, got {associations:?}"
    );
    assert_eq!(
        rules_on(&router, case, bus).await.len(),
        2,
        "case {case:?}: the bus carries one rule per association"
    );

    // The first instance stops using the integration: its association and its rule go, the
    // other stands, and the integration is still undeletable.
    let (first_instance, first_association) = associated[0].clone();
    let deleted = rest(
        &router,
        "connect",
        "DELETE",
        &format!("/instance/{first_instance}/integration-associations/{first_association}"),
        None,
    )
    .await;
    assert_eq!(
        deleted.status, 200,
        "case {case:?}: DeleteIntegrationAssociation got {} {}",
        deleted.status, deleted.body
    );
    let left = event_integration_associations(&router, case, integration).await;
    assert_eq!(
        left.len(),
        1,
        "case {case:?}: the other instance's association stands, got {left:?}"
    );
    assert_eq!(
        left[0]["ClientAssociationMetadata"],
        json!({ INSTANCE_ID_METADATA_KEY: associated[1].0 }),
        "case {case:?}: the association left is the second instance's, got {}",
        left[0]
    );
    let rules = rules_on(&router, case, bus).await;
    assert_eq!(
        rules.len(),
        1,
        "case {case:?}: one rule is left on the bus, got {rules:?}"
    );
    assert_eq!(
        rules[0]["Name"],
        left[0]["EventBridgeRuleName"],
        "case {case:?}: the rule left is the one the standing association names, got {}",
        rules[0]
    );
    let refused = delete_event_integration(&router, integration).await;
    assert_eq!(
        refused.status, 400,
        "case {case:?}: an integration one instance still uses is not deletable, got {} {}",
        refused.status, refused.body
    );
}
