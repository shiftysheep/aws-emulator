// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for which module version a flow may attach, and with what
//! settings.
//!
//! The rule under test is about the module catalog and the link's own flows, not
//! about one recorded request: a flow's module attaches a version the catalog
//! reports as attachable — `ACTIVE` and available — while a version the catalog
//! reports in a terminal status may only be KEPT where the link's flows already
//! attach it, at no higher share of the flow's traffic; and the module's
//! settings are stated against THAT version, its `selectedActions` chosen from
//! the version's `configurableActions` (required where the version exposes more
//! than one) and its `configurationValues` satisfying the version's
//! `configurationSchema`. A configuration that breaks any of those is refused
//! with the modelled `ValidationException` (400) and changes nothing.
//!
//! The tables span what the rule generalises over: every module and version the
//! catalog holds, each way a stated version can fail to resolve (an unheld
//! module, an unheld version, an ARN naming no version), each status the catalog
//! reports, each way a selection can disagree with the version's capabilities,
//! and each way stated parameters can fail the version's schema.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_rtbfabric_rtbfabric::ops::types::{
    Flow, FlowModule, FlowPipeline, SequentialPipeline,
};
use service_com_amazonaws_rtbfabric_rtbfabric::state::{
    listed_modules, AvailableModule, AvailableModuleVersion, ComAmazonawsRtbfabricRtbfabricState,
    MODULE_VERSION_STATUS_ACTIVE, MODULE_VERSION_STATUS_DEPRECATED,
};
use service_com_amazonaws_rtbfabric_rtbfabric::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region the test signs for.
const REGION: &str = "us-west-2";

/// The modelled client error a configuration this service does not admit is
/// refused with (`smithy_query(query="operation", operation="PutLinkFlows")`:
/// `errors` carries `ValidationException` at `httpError` 400).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The status a link reaches once its own lifecycle and every change it has
/// taken are in service.
const LINK_ACTIVE: &str = "ACTIVE";

/// How long a poll waits for a status the clock owes before it gives up. Far
/// above any span this service owes a transition, so a slow or loaded host
/// changes how many times the loop looks, never whether it succeeds.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits between two looks.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// `LinkLogSettings` with its one required member, as
/// `smithy_query(query="shape", shape="LinkLogSettings")` declares it.
fn log_settings() -> Value {
    json!({ "applicationLogs": { "sampling": { "errorLog": 100.0, "filterLog": 0.0 } } })
}

fn text(body: &Value, member: &str) -> String {
    body[member].as_str().unwrap_or_default().to_string()
}

/// The ARN of `version` of the module `module_id`, as the modelled
/// `ModuleVersionArn` spells it: the partition and this service's namespace, the
/// Region, an EMPTY account field, then the module and the version
/// (`smithy_query(query="shape", shape="ModuleVersionArn")`).
fn module_version_arn(module_id: &str, version: &str) -> String {
    format!("arn:aws:rtbfabric:{REGION}::modules/{module_id}/versions/{version}")
}

/// The capabilities a version exposes, as a flow's `selectedActions` states
/// them.
fn exposed_actions(version: &AvailableModuleVersion) -> Vec<String> {
    version
        .configurable_actions
        .iter()
        .map(|action| (*action).to_string())
        .collect()
}

/// What a flow's `selectedActions` states for `version`: the capabilities it
/// exposes, or nothing at all where it exposes none — "If it exposes none, omit
/// this field" (`smithy_query(query="shape", shape="FlowModule")`, member
/// `selectedActions`).
fn selected_actions(version: &AvailableModuleVersion) -> Option<Vec<String>> {
    let exposed = exposed_actions(version);
    (!exposed.is_empty()).then_some(exposed)
}

/// The first catalog entry in `status` whose version satisfies `wanted`, read out
/// of the catalog the module reads answer from.
fn catalog_entry(
    status: &str,
    wanted: fn(&AvailableModuleVersion) -> bool,
) -> (&'static AvailableModule, &'static AvailableModuleVersion) {
    listed_modules()
        .into_iter()
        .find_map(|module| {
            module
                .listed_versions()
                .into_iter()
                .find(|version| version.status == status && wanted(version))
                .map(|version| (module, version))
        })
        .unwrap_or_else(|| panic!("the catalog holds a {status} version the test needs"))
}

/// Any version in `status`, whatever else it carries.
fn any_version(_: &AvailableModuleVersion) -> bool {
    true
}

/// One flow named `name` whose sequential pipeline runs the one module `module`.
fn one_flow(name: &str, module: Value) -> Value {
    json!({ "name": name, "pipeline": { "sequential": { "modules": [module] } } })
}

/// A flow module attaching `arn` with the capabilities `actions`, and the
/// parameters `values` where it states any.
fn flow_module(name: &str, arn: &str, actions: Option<Vec<String>>, values: Option<&str>) -> Value {
    let mut module = json!({ "name": name, "moduleVersionArn": arn });
    if let Some(actions) = actions {
        module["selectedActions"] = json!(actions);
    }
    if let Some(values) = values {
        module["configurationValues"] = json!(values);
    }
    module
}

/// The one emulated service, behind the same `MultiServiceRouter` the production
/// router assembles, so these calls take the real deserialize -> validate ->
/// handle -> serialize path.
struct Fabric {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Fabric {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// Send one restJson1 request and return `(status, the error code, parsed
    /// body)`.
    async fn send(&self, method: &str, path: &str, body: Option<Value>) -> (u16, String, Value) {
        let bytes = match body {
            Some(body) => Bytes::from(serde_json::to_vec(&body).expect("serialize the body")),
            None => Bytes::new(),
        };
        let request = ::http::Request::builder()
            .method(method)
            .uri(format!("https://rtbfabric.{REGION}.amazonaws.com{path}"))
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/rtbfabric/aws4_request, \
                     SignedHeaders=host, Signature=00"
                ),
            )
            .body(bytes)
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, code, parsed)
    }

    /// A link between a fresh gateway pair, brought up: the peer accepts the
    /// request and the clock then makes the link's own status due. Answers with
    /// the requester's id and the link's id.
    async fn active_link(&self, token: &str) -> (String, String) {
        let (status, _, requester) = self
            .send(
                "POST",
                "/requester-gateway",
                Some(json!({
                    "vpcId": "vpc-0123456789abcdef0",
                    "subnetIds": ["subnet-0123456789abcdef0"],
                    "securityGroupIds": ["sg-0123456789abcdef0"],
                    "clientToken": format!("{token}-requester"),
                })),
            )
            .await;
        assert_eq!(status, 200, "CreateRequesterGateway: {status} {requester:?}");
        let (status, _, responder) = self
            .send(
                "POST",
                "/responder-gateway",
                Some(json!({
                    "vpcId": "vpc-0123456789abcdef0",
                    "subnetIds": ["subnet-0123456789abcdef0"],
                    "securityGroupIds": ["sg-0123456789abcdef0"],
                    "port": 443,
                    "protocol": "HTTPS",
                    "domainName": "responder.example.com",
                    "clientToken": format!("{token}-responder"),
                })),
            )
            .await;
        assert_eq!(status, 200, "CreateResponderGateway: {status} {responder:?}");
        let requester_id = text(&requester, "gatewayId");
        let responder_id = text(&responder, "gatewayId");

        let (status, _, link) = self
            .send(
                "POST",
                &format!("/gateway/{requester_id}/create-link"),
                Some(json!({ "peerGatewayId": responder_id, "logSettings": log_settings() })),
            )
            .await;
        assert_eq!(status, 200, "CreateLink: {status} {link:?}");
        let link_id = text(&link, "linkId");
        let (status, _, accepted) = self
            .send(
                "POST",
                &format!("/gateway/{responder_id}/link/{link_id}/accept"),
                Some(json!({ "logSettings": log_settings() })),
            )
            .await;
        assert_eq!(status, 200, "AcceptLink: {status} {accepted:?}");
        self.poll_active(&requester_id, &link_id).await;
        (requester_id, link_id)
    }

    /// Read a link, asserting the read itself answered.
    async fn read_link(&self, gateway_id: &str, link_id: &str) -> Value {
        let path = format!("/gateway/{gateway_id}/link/{link_id}");
        let (status, _, body) = self.send("GET", &path, None).await;
        assert_eq!(
            status, 200,
            "expected a read of {path:?} to answer 200, got {status} {body:?}"
        );
        body
    }

    /// Read a link until it reports the settled status, and answer with that
    /// reading.
    ///
    /// A settled status is owed by the clock, so the test waits for the
    /// CONDITION rather than for a span: it looks again until the status holds,
    /// giving up only once [`POLL_DEADLINE`] has passed.
    async fn poll_active(&self, gateway_id: &str, link_id: &str) -> Value {
        let deadline = Instant::now() + POLL_DEADLINE;
        loop {
            let body = self.read_link(gateway_id, link_id).await;
            if text(&body, "status") == LINK_ACTIVE {
                return body;
            }
            assert!(
                Instant::now() < deadline,
                "expected link {link_id:?} to reach {LINK_ACTIVE:?}, got {:?}",
                body["status"]
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// The concurrency precondition a link's reader hands out, which the write
    /// presents back.
    async fn lock_token(&self, gateway_id: &str, link_id: &str) -> String {
        text(&self.read_link(gateway_id, link_id).await, "lockToken")
    }

    /// Call `PutLinkFlows` over the wire with the link's current precondition.
    async fn put_flows(
        &self,
        gateway_id: &str,
        link_id: &str,
        flows: Vec<Value>,
    ) -> (u16, String, Value) {
        let lock_token = self.lock_token(gateway_id, link_id).await;
        self.send(
            "PUT",
            &format!("/gateway/{gateway_id}/link/{link_id}/flows"),
            Some(json!({ "lockToken": lock_token, "flows": flows })),
        )
        .await
    }

    /// How many changes the store's ledger holds in all — what a refused call
    /// must not add to.
    fn updates_held(&self) -> usize {
        let state = self.engine.state::<ComAmazonawsRtbfabricRtbfabricState>();
        let store = state.lock();
        store.updates.len()
    }

    /// Put `flows` in service on every stored link between two gateways.
    ///
    /// The catalog this emulator holds is fixed, so no sequence of calls can
    /// attach a version while it is `ACTIVE` and then see it deprecated: the one
    /// state in which a terminal version is already in a link's flows is reached
    /// by writing it, which is what this does.
    fn seed_flows_in_service(&self, flows: Vec<Flow>) {
        let state = self.engine.state::<ComAmazonawsRtbfabricRtbfabricState>();
        let mut store = state.lock();
        for link in store.links.values_mut() {
            link.flows.accept(flows.clone());
            link.flows.commit();
        }
    }
}

/// Every version the catalog reports as attachable is attached, with the
/// capabilities that version exposes, and the configuration round-trips through
/// the link's own reader once the change commits.
///
/// The rows are the catalog's own `ACTIVE` entries rather than one example: each
/// of them is stated on a link of its own and read back.
#[tokio::test]
async fn every_attachable_catalog_version_is_attached_and_round_trips() {
    let fabric = Fabric::new();
    let mut attached = 0_usize;
    for module in listed_modules() {
        for version in module
            .listed_versions()
            .into_iter()
            .filter(|version| version.status == MODULE_VERSION_STATUS_ACTIVE)
        {
            let case = format!("{}@{}", module.module_id, version.version);
            let arn = module_version_arn(module.module_id, version.version);
            let (gateway_id, link_id) = fabric.active_link(&format!("attach-{attached}")).await;
            let flows = vec![one_flow(
                "Main",
                flow_module("Attached", &arn, selected_actions(version), None),
            )];

            let (status, code, answered) = fabric.put_flows(&gateway_id, &link_id, flows).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the attachable version to be taken, got {status} {code} \
                 {answered:?}"
            );

            let read = fabric.poll_active(&gateway_id, &link_id).await;
            let reported = read["flows"][0]["pipeline"]["sequential"]["modules"][0].clone();
            assert_eq!(
                text(&reported, "moduleVersionArn"),
                arn,
                "case {case:?}: expected the reader to answer the attached version, got {read:?}"
            );
            assert_eq!(
                reported["selectedActions"],
                selected_actions(version).map_or(Value::Null, |actions| json!(actions)),
                "case {case:?}: expected the reader to answer the stated capabilities, got \
                 {read:?}"
            );
            attached += 1;
        }
    }
    assert!(
        attached > 1,
        "expected the catalog to hold more than one attachable version, attached {attached}"
    );
}

/// One row of the refusal table: what the configuration states, and a name for
/// it.
struct Refused {
    case: &'static str,
    flows: Vec<Value>,
}

/// The configurations a link does not take, each stating one thing the module
/// catalog does not admit.
fn refused_rows() -> Vec<Refused> {
    let (active_module, active) = catalog_entry(MODULE_VERSION_STATUS_ACTIVE, any_version);
    let active_arn = module_version_arn(active_module.module_id, active.version);
    let (deprecated_module, deprecated) =
        catalog_entry(MODULE_VERSION_STATUS_DEPRECATED, any_version);
    let deprecated_arn = module_version_arn(deprecated_module.module_id, deprecated.version);
    let (schema_module, with_schema) = catalog_entry(MODULE_VERSION_STATUS_ACTIVE, |version| {
        version.configuration_schema.is_some()
    });
    let schema_arn = module_version_arn(schema_module.module_id, with_schema.version);
    let (several_module, several_actions) =
        catalog_entry(MODULE_VERSION_STATUS_ACTIVE, |version| {
            version.configurable_actions.len() > 1
        });
    let several_arn = module_version_arn(several_module.module_id, several_actions.version);
    // A capability of the modelled `ConfigurableAction` enum
    // (`smithy_query(query="shape", shape="ConfigurableAction")`) that the
    // version above does not expose.
    let unexposed = ["FILTER", "ENRICH_REQUEST_EXT", "ENRICH_REQUEST_HEADERS", "OBSERVE"]
        .into_iter()
        .find(|action| !active.configurable_actions.contains(action))
        .expect("a capability the version does not expose");
    // The property the catalog's own schema names, and a value of a type it does
    // NOT declare for it, read off that schema rather than written here.
    let schema: Value = serde_json::from_str(
        with_schema
            .configuration_schema
            .expect("the version carries a configurationSchema"),
    )
    .expect("the configurationSchema is a JSON document");
    let property = schema["properties"]
        .as_object()
        .and_then(|properties| properties.keys().next().cloned())
        .expect("the schema names a property");
    let mistyped = match schema["properties"][&property]["type"]
        .as_str()
        .unwrap_or_default()
    {
        "string" => json!(7),
        _ => json!("not-of-the-declared-type"),
    };

    vec![
        Refused {
            case: "a module the catalog does not hold",
            flows: vec![one_flow(
                "Main",
                flow_module(
                    "Bogus",
                    &module_version_arn("module-doesnotexist", "9.9.9"),
                    Some(vec!["OBSERVE".to_string()]),
                    None,
                ),
            )],
        },
        Refused {
            case: "a version a catalog module does not hold",
            flows: vec![one_flow(
                "Main",
                flow_module(
                    "Bogus",
                    &module_version_arn(active_module.module_id, "9.9.9"),
                    selected_actions(active),
                    None,
                ),
            )],
        },
        Refused {
            case: "a version the catalog reports as no longer attachable",
            flows: vec![one_flow(
                "Main",
                flow_module(
                    "Deprecated",
                    &deprecated_arn,
                    selected_actions(deprecated),
                    None,
                ),
            )],
        },
        Refused {
            case: "a capability the version does not expose",
            flows: vec![one_flow(
                "Main",
                flow_module(
                    "Unexposed",
                    &active_arn,
                    Some(vec![unexposed.to_string()]),
                    None,
                ),
            )],
        },
        Refused {
            case: "no capability chosen where the version exposes more than one",
            flows: vec![one_flow(
                "Main",
                flow_module("Unchosen", &several_arn, None, None),
            )],
        },
        // A version carrying NO `configurationSchema` takes no parameters at
        // all; every entry of the published catalog carries one, so that rule is
        // stated against a version record carrying none, in the tests of
        // `state::attachable_versions`.
        Refused {
            case: "parameters of a type the version's configurationSchema does not declare",
            flows: vec![one_flow(
                "Main",
                flow_module(
                    "Mistyped",
                    &schema_arn,
                    selected_actions(with_schema),
                    Some(&format!(r#"{{"{property}":{mistyped}}}"#)),
                ),
            )],
        },
        Refused {
            case: "a parameter the version's configurationSchema does not name",
            flows: vec![one_flow(
                "Main",
                flow_module(
                    "Unknown",
                    &schema_arn,
                    selected_actions(with_schema),
                    Some(r#"{"noSuchParameter":true}"#),
                ),
            )],
        },
        Refused {
            case: "parameters that are no JSON document at all",
            flows: vec![one_flow(
                "Main",
                flow_module(
                    "Malformed",
                    &schema_arn,
                    selected_actions(with_schema),
                    Some("{"),
                ),
            )],
        },
        Refused {
            case: "one unattachable module beside an attachable one",
            flows: vec![json!({
                "name": "Main",
                "pipeline": { "phased": { "phases": [
                    { "modules": [flow_module(
                        "Attachable",
                        &active_arn,
                        selected_actions(active),
                        None,
                    )] },
                    { "modules": [flow_module(
                        "Bogus",
                        &module_version_arn("module-doesnotexist", "1.0.0"),
                        Some(vec!["OBSERVE".to_string()]),
                        None,
                    )] },
                ] } },
            })],
        },
    ]
}

/// A configuration the module catalog does not admit is refused with the
/// modelled `ValidationException` (400), and changes nothing: the link keeps the
/// flows it had, the precondition it stands at is unchanged, and no change is
/// recorded in the ledger.
#[tokio::test]
async fn an_unattachable_configuration_is_refused_and_changes_nothing() {
    let fabric = Fabric::new();
    let (gateway_id, link_id) = fabric.active_link("refusals").await;

    // A configuration the catalog DOES admit, put in service first, so each
    // refusal below is measured against flows a reader reports rather than
    // against an unconfigured link.
    let (module, version) = catalog_entry(MODULE_VERSION_STATUS_ACTIVE, any_version);
    let arn = module_version_arn(module.module_id, version.version);
    let in_service = vec![one_flow(
        "Main",
        flow_module("InService", &arn, selected_actions(version), None),
    )];
    let (status, code, answered) = fabric
        .put_flows(&gateway_id, &link_id, in_service.clone())
        .await;
    assert_eq!(
        status, 200,
        "expected the attachable configuration to be taken, got {status} {code} {answered:?}"
    );
    let committed = fabric.poll_active(&gateway_id, &link_id).await;
    let served = committed["flows"].clone();
    let token = text(&committed, "lockToken");
    let ledger = fabric.updates_held();

    for row in refused_rows() {
        let case = row.case;
        let (status, code, body) = fabric.put_flows(&gateway_id, &link_id, row.flows).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the modelled ValidationException status, got {status} {code} \
             {body:?}"
        );
        assert_eq!(
            text(&body, "__type"),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected the modelled error code, got {:?}",
            body["__type"]
        );
        assert!(
            !text(&body, "message").is_empty(),
            "case {case:?}: expected the refusal to say what was not attachable, got {body:?}"
        );

        let read = fabric.read_link(&gateway_id, &link_id).await;
        assert_eq!(
            read["flows"], served,
            "case {case:?}: expected the refused change to leave the link's flows as they were, \
             got {read:?}"
        );
        assert_eq!(
            text(&read, "lockToken"),
            token,
            "case {case:?}: expected the refused change to leave the precondition as it was, got \
             {read:?}"
        );
        assert_eq!(
            fabric.updates_held(),
            ledger,
            "case {case:?}: expected the refused change to record no update"
        );
    }

    // The link still takes a configuration the catalog admits, so what the rows
    // above were refused for is the configuration they stated and not the link.
    let (status, code, answered) = fabric.put_flows(&gateway_id, &link_id, in_service).await;
    assert_eq!(
        status, 200,
        "expected the link to keep taking an attachable configuration, got {status} {code} \
         {answered:?}"
    );
}

/// A version the catalog reports as no longer attachable is KEPT where the
/// link's flows already attach it — and only at no higher share of the flow's
/// traffic than it already holds.
#[tokio::test]
async fn a_deprecated_version_already_in_the_flows_is_kept_at_no_higher_share() {
    let fabric = Fabric::new();
    let (gateway_id, link_id) = fabric.active_link("kept").await;
    let (module, deprecated) = catalog_entry(MODULE_VERSION_STATUS_DEPRECATED, any_version);
    let arn = module_version_arn(module.module_id, deprecated.version);
    let actions = exposed_actions(deprecated);

    // The share the link's flows already hold the version at.
    let held_share = 25.0_f32;
    fabric.seed_flows_in_service(vec![Flow {
        name: "Main".to_string(),
        pipeline: FlowPipeline::Sequential(SequentialPipeline {
            modules: vec![FlowModule {
                name: "Kept".to_string(),
                module_version_arn: arn.clone(),
                selected_actions: Some(actions.clone()),
                activation_percentage: Some(held_share),
                ..FlowModule::default()
            }],
        }),
    }]);

    let keep = |share: f32| {
        let mut module = flow_module("Kept", &arn, Some(actions.clone()), None);
        module["activationPercentage"] = json!(share);
        vec![one_flow("Main", module)]
    };

    // The same share is kept.
    let (status, code, answered) = fabric
        .put_flows(&gateway_id, &link_id, keep(held_share))
        .await;
    assert_eq!(
        status, 200,
        "expected a version the link's flows already attach to be kept, got {status} {code} \
         {answered:?}"
    );
    fabric.poll_active(&gateway_id, &link_id).await;

    // A lower share is kept too.
    let (status, code, answered) = fabric
        .put_flows(&gateway_id, &link_id, keep(held_share / 5.0))
        .await;
    assert_eq!(
        status, 200,
        "expected a kept version to take a lower share of the traffic, got {status} {code} \
         {answered:?}"
    );
    fabric.poll_active(&gateway_id, &link_id).await;

    // A higher share is not.
    let (status, code, refused) = fabric
        .put_flows(&gateway_id, &link_id, keep(held_share * 2.0))
        .await;
    assert_eq!(
        status, 400,
        "expected a kept version not to be given a higher share of the traffic, got {status} \
         {code} {refused:?}"
    );
    assert_eq!(
        text(&refused, "__type"),
        VALIDATION_EXCEPTION,
        "expected the modelled error code, got {:?}",
        refused["__type"]
    );
}

/// One parameter document a flow states, and whether the version's published
/// schema admits it.
struct Parameters {
    case: String,
    values: String,
    admitted: bool,
}

/// Text of `length` characters a declared pattern admits: the catalog's patterns
/// admit alphanumerics, so an alphanumeric filler satisfies every one of them
/// while punctuation satisfies none.
fn filler(length: u64) -> String {
    "a".repeat(usize::try_from(length).unwrap_or_default())
}

/// What a version's published `configurationSchema` admits and refuses, read off
/// the schema's own declarations rather than written per module: for every
/// property the schema names, the value AT each bound the declaration states and
/// one PAST it. A property whose declaration states no bound contributes no row,
/// so a schema of unbounded properties yields none.
fn parameter_rows(version: &AvailableModuleVersion) -> Vec<Parameters> {
    let Some(schema) = version.configuration_schema else {
        return Vec::new();
    };
    let document: Value =
        serde_json::from_str(schema).expect("the configurationSchema is a JSON document");
    // Each row states ONE property, which a schema requiring a sibling would
    // refuse for the sibling rather than for the bound under test.
    if document.get("required").is_some() {
        return Vec::new();
    }
    let Some(properties) = document["properties"].as_object() else {
        return Vec::new();
    };
    let mut rows: Vec<Parameters> = Vec::new();
    for (name, declared) in properties {
        let mut row = |case: &str, value: Value, admitted: bool| {
            let mut object = serde_json::Map::new();
            object.insert(name.clone(), value);
            rows.push(Parameters {
                case: format!("{name} {case}"),
                values: Value::Object(object).to_string(),
                admitted,
            });
        };
        match declared["type"].as_str().unwrap_or_default() {
            "string" => {
                let shortest = declared["minLength"].as_u64();
                if let Some(shortest) = shortest {
                    row("at its shortest", json!(filler(shortest)), true);
                    row(
                        "one character shorter than its shortest",
                        json!(filler(shortest.saturating_sub(1))),
                        false,
                    );
                }
                if let Some(longest) = declared["maxLength"].as_u64() {
                    row("at its longest", json!(filler(longest)), true);
                    row(
                        "one character longer than its longest",
                        json!(filler(longest + 1)),
                        false,
                    );
                }
                if declared["pattern"].is_string() {
                    row(
                        "breaking the pattern it declares",
                        json!("!".repeat(
                            usize::try_from(shortest.unwrap_or(1).max(1)).unwrap_or(1)
                        )),
                        false,
                    );
                }
            }
            "integer" | "number" => {
                if let Some(least) = declared["minimum"].as_i64() {
                    row("at its least", json!(least), true);
                    row("one below its least", json!(least - 1), false);
                }
                if let Some(most) = declared["maximum"].as_i64() {
                    row("at its most", json!(most), true);
                    row("one above its most", json!(most + 1), false);
                }
            }
            _ => {}
        }
    }
    rows
}

/// A version's published `configurationSchema` describes the parameters that
/// module takes, so a document stating a parameter WITHIN the bounds the schema
/// declares is attached and read back, and one outside them is refused with the
/// modelled `ValidationException` (400).
///
/// The rows are generated from each published schema rather than written for one
/// module: every property of every attachable version's schema, at each bound its
/// own declaration states and one past that bound.
#[tokio::test]
async fn published_parameters_are_admitted_within_their_bounds_and_refused_outside() {
    let fabric = Fabric::new();
    let mut tried = 0_usize;
    for module in listed_modules() {
        for version in module
            .listed_versions()
            .into_iter()
            .filter(|version| version.status == MODULE_VERSION_STATUS_ACTIVE)
        {
            let rows = parameter_rows(version);
            if rows.is_empty() {
                continue;
            }
            let arn = module_version_arn(module.module_id, version.version);
            let (gateway_id, link_id) = fabric.active_link(&format!("parameters-{tried}")).await;
            for row in rows {
                let case = format!("{}@{}: {}", module.module_id, version.version, row.case);
                let flows = vec![one_flow(
                    "Main",
                    flow_module(
                        "Configured",
                        &arn,
                        selected_actions(version),
                        Some(&row.values),
                    ),
                )];
                let (status, code, body) = fabric.put_flows(&gateway_id, &link_id, flows).await;
                if row.admitted {
                    assert_eq!(
                        status, 200,
                        "case {case:?}: expected the published schema to admit {:?}, got {status} \
                         {code} {body:?}",
                        row.values
                    );
                    let read = fabric.poll_active(&gateway_id, &link_id).await;
                    let reported = read["flows"][0]["pipeline"]["sequential"]["modules"][0].clone();
                    assert_eq!(
                        text(&reported, "configurationValues"),
                        row.values,
                        "case {case:?}: expected the link's reader to answer the parameters it \
                         took, got {read:?}"
                    );
                } else {
                    assert_eq!(
                        status, 400,
                        "case {case:?}: expected the published schema to refuse {:?}, got {status} \
                         {code} {body:?}",
                        row.values
                    );
                    assert_eq!(
                        text(&body, "__type"),
                        VALIDATION_EXCEPTION,
                        "case {case:?}: expected the modelled error code, got {body:?}"
                    );
                }
                tried += 1;
            }
        }
    }
    assert!(
        tried > 4,
        "expected the catalog's published schemas to declare bounds to try, tried {tried}"
    );
}
