// SPDX-License-Identifier: CC0-1.0

//! The MANAGED OUTPUT a MediaConnect flow gains while this service creates an input that
//! names it, across the three services the rule spans — MediaLive, MediaConnect and IAM,
//! mounted on ONE engine in this crate's own test binary.
//!
//! RULE: `CreateInput`'s `MediaConnectFlows` is "a list of the MediaConnect Flows that you
//! want to use in this input" and `RoleArn` is "the ARN of the role this input assumes during
//! and after creation" (`smithy_query(query="operation",operation="CreateInput")`). Naming a
//! flow is a WRITE on that flow: it gains one output owned by this service, which MediaConnect
//! reports as `Output$MediaLiveInputArn` — "the input ARN of the MediaLive channel. This
//! parameter is relevant only for outputs that were added by creating a MediaLive input"
//! (`smithy_query(query="shape",shape="Output",member="MediaLiveInputArn",
//! model_path="services/service-com-amazonaws-mediaconnect-mediaconnect/smithy-model/com-amazonaws-mediaconnect-mediaconnect.json")`).
//! So an input owns exactly one such output on each flow it names and none anywhere else: a
//! write that stops naming a flow gives that flow's output up, a delete gives every one of
//! them up, and no request of MediaConnect configures or removes one. The write is made under
//! the supplied role, so a role whose permissions IAM answers as not allowing the
//! managed-add-output action on a named flow cannot make it, and the call that asked for it is
//! refused with this service's `ConflictException` (409) instead, creating nothing.
//!
//! The rows vary what the rule generalises over: how many flows the input names, which flows
//! of the account they are, which call writes the naming (`CreateInput`, `UpdateInput`,
//! `DeleteInput`), and — for the right — the action, the resource and the effect the role's
//! policy states, including a policy that states nothing about the action at all.
//!
//! Why the suite mounts three services: the input and the role check are MediaLive's, the flow
//! and its outputs are MediaConnect's, and the permissions in force on the role are IAM's, so
//! the rule is observable only where all three answer on one engine. It is mounted in THIS
//! crate's test binary rather than the router's, because that one target links every service
//! crate of the workspace and the x86-64 release refuses to link a binary whose code reaches
//! further than the limit the merge gate measures.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

/// The region every call below is signed for, and so the region all three services mint their
/// ARNs in.
const REGION: &str = "us-west-2";

/// The collection URI `CreateInput` and `ListInputs` are bound to
/// (`smithy_query(query="operation",operation="CreateInput,ListInputs")`: POST and GET
/// /prod/inputs).
const INPUTS: &str = "/prod/inputs";

/// The collection URI `CreateFlow` is bound to
/// (`smithy_query(query="operation",operation="CreateFlow")`: POST /v1/flows).
const FLOWS: &str = "/v1/flows";

/// The managed-output action a MediaLive input's role has to be allowed, as an IAM policy
/// statement names it.
const MANAGED_ADD_OUTPUT: &str = "mediaconnect:ManagedAddOutput";

/// The other managed action the recorded under-privileged role DOES carry, so a row can grant
/// the role something about MediaConnect without granting the action under test.
const MANAGED_DESCRIBE_FLOW: &str = "mediaconnect:ManagedDescribeFlow";

/// The three services this rule spans, over ONE engine, plus an IAM client over the router's
/// own in-process callback — the seam the role check reaches IAM through.
struct Emulator {
    router: MultiServiceRouter,
    iam: ::aws_sdk_iam::Client,
}

fn emulator() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // This suite exercises service behaviour, not request signing.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_mediaconnect_mediaconnect::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_medialive_medialive::EmulatedService::new(
        engine,
    ));
    let callback = EmbeddedEmulator::from_router(router.clone());
    let iam = ::aws_sdk_iam::Client::from_conf(
        ::aws_sdk_iam::Config::builder()
            .behavior_version(::aws_sdk_iam::config::BehaviorVersion::latest())
            .region(::aws_sdk_iam::config::Region::new(REGION.to_string()))
            .endpoint_url(format!("https://iam.{REGION}.amazonaws.com"))
            .credentials_provider(callback.aws_credentials_provider())
            .http_client(callback.http_client())
            .retry_config(::aws_sdk_iam::config::retry::RetryConfig::disabled())
            .timeout_config(::aws_sdk_iam::config::timeout::TimeoutConfig::disabled())
            .identity_cache(::aws_sdk_iam::config::IdentityCache::no_cache())
            .stalled_stream_protection(
                ::aws_sdk_iam::config::StalledStreamProtectionConfig::disabled(),
            )
            .build(),
    );
    Emulator { router, iam }
}

impl Emulator {
    /// Dispatch one restJson1 request signed for `signing_name`, which is what the router picks
    /// the service from, and read back its status, its error code and its JSON body.
    async fn dispatch(
        &self,
        signing_name: &str,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> (u16, Option<String>, Value) {
        let host = format!("{signing_name}.{REGION}.amazonaws.com");
        let payload = body.map_or_else(Bytes::new, |value| Bytes::from(value.to_string()));
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{path}"))
            .header("host", &host)
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/\
                     aws4_request, SignedHeaders=host, Signature=abc"
                ),
            )
            .body(payload)
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(ToString::to_string);
        let bytes = response.into_body().to_vec();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, code, parsed)
    }

    /// One MediaLive call.
    async fn medialive(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> (u16, Option<String>, Value) {
        self.dispatch("medialive", method, path, body).await
    }

    /// One MediaConnect call.
    async fn mediaconnect(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> (u16, Option<String>, Value) {
        self.dispatch("mediaconnect", method, path, body).await
    }

    /// Create one flow carrying ONE output a request configured, and answer
    /// `(flow ARN, that output's ARN)` — so every assertion below can tell the output the
    /// caller asked for from the one this service owns.
    async fn create_flow(&self, name: &str) -> (String, String) {
        let (status, code, created) = self
            .mediaconnect(
                "POST",
                FLOWS,
                Some(json!({
                    "name": name,
                    "source": {
                        "name": format!("{name}-src"),
                        "protocol": "zixi-push",
                        "whitelistCidr": "203.0.113.0/24",
                    },
                    "outputs": [{
                        "name": format!("{name}-out"),
                        "protocol": "zixi-pull",
                    }],
                })),
            )
            .await;
        assert_eq!(
            (status, code.as_deref()),
            (201, None),
            "setup: CreateFlow({name}) expected 201, got {status} {code:?}: {created}"
        );
        let flow_arn = created["flow"]["flowArn"]
            .as_str()
            .unwrap_or_else(|| panic!("setup: the minted flow carries its ARN: {created}"))
            .to_string();
        let output_arn = created["flow"]["outputs"][0]["outputArn"]
            .as_str()
            .unwrap_or_else(|| panic!("setup: the configured output carries its ARN: {created}"))
            .to_string();
        (flow_arn, output_arn)
    }

    /// `DescribeFlow` on `flow_arn`, which must answer 200.
    async fn described_flow(&self, case: &str, flow_arn: &str) -> Value {
        let (status, code, described) = self
            .mediaconnect("GET", &format!("{FLOWS}/{flow_arn}"), None)
            .await;
        assert_eq!(
            (status, code.as_deref()),
            (200, None),
            "case {case:?}: DescribeFlow({flow_arn}) expected 200, got {status} {code:?}: \
             {described}"
        );
        described["flow"].clone()
    }

    /// The `(mediaLiveInputArn, outputArn)` of every output of `flow_arn` that carries a
    /// MediaLive input ARN, in the order the flow lists them.
    async fn managed_outputs(&self, case: &str, flow_arn: &str) -> Vec<(String, String)> {
        let flow = self.described_flow(case, flow_arn).await;
        flow["outputs"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|output| {
                Some((
                    output["mediaLiveInputArn"].as_str()?.to_string(),
                    output["outputArn"].as_str().unwrap_or_default().to_string(),
                ))
            })
            .collect()
    }

    /// Whether the flow `flow_arn` still lists the output `output_arn`.
    async fn flow_lists_output(&self, case: &str, flow_arn: &str, output_arn: &str) -> bool {
        let flow = self.described_flow(case, flow_arn).await;
        flow["outputs"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .any(|output| output["outputArn"].as_str() == Some(output_arn))
    }

    /// `CreateInput` for a MEDIACONNECT input named `name` that names `flows` and assumes
    /// `role_arn`.
    async fn create_input(
        &self,
        name: &str,
        flows: &[&str],
        role_arn: &str,
    ) -> (u16, Option<String>, Value) {
        self.medialive(
            "POST",
            INPUTS,
            Some(json!({
                "name": name,
                "type": "MEDIACONNECT",
                "requestId": format!("{name}-token"),
                "roleArn": role_arn,
                "mediaConnectFlows": flows
                    .iter()
                    .map(|flow| json!({ "flowArn": flow }))
                    .collect::<Vec<Value>>(),
            })),
        )
        .await
    }

    /// How many inputs this account lists under `name` — nothing is what a REFUSED create
    /// leaves behind.
    async fn inputs_named(&self, case: &str, name: &str) -> usize {
        let (status, code, listed) = self.medialive("GET", INPUTS, None).await;
        assert_eq!(
            (status, code.as_deref()),
            (200, None),
            "case {case:?}: ListInputs expected 200, got {status} {code:?}: {listed}"
        );
        listed["inputs"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter(|input| input["name"].as_str() == Some(name))
            .count()
    }

    /// Create `role_name` through IAM itself, trusting this service and carrying `statements`
    /// as its one inline permissions policy, and answer the ARN IAM minted.
    async fn role_allowing(&self, role_name: &str, statements: Value) -> String {
        let trust = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": { "Service": "medialive.amazonaws.com" },
                "Action": "sts:AssumeRole",
            }],
        })
        .to_string();
        let arn = self
            .iam
            .create_role()
            .role_name(role_name)
            .assume_role_policy_document(trust)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("setup: IAM must create the role {role_name}: {error:?}")
            })
            .role()
            .map(|role| role.arn().to_string())
            .unwrap_or_else(|| panic!("setup: IAM must report an ARN for {role_name}"));
        self.grant(role_name, "managed-flow-access", statements).await;
        arn
    }

    /// Put `statements` on `role_name` as the inline policy `policy_name`, which is how a row
    /// states what the role may do — and how the last case GRANTS the action a refused role was
    /// missing.
    async fn grant(&self, role_name: &str, policy_name: &str, statements: Value) {
        self.iam
            .put_role_policy()
            .role_name(role_name)
            .policy_name(policy_name)
            .policy_document(json!({ "Version": "2012-10-17", "Statement": statements }).to_string())
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("setup: IAM must put {policy_name} on {role_name}: {error:?}")
            });
    }
}

/// One `Allow` statement of `actions` on `resources`.
fn allow(actions: &[&str], resources: &[&str]) -> Value {
    json!([{ "Effect": "Allow", "Action": actions, "Resource": resources }])
}

/// The sentence a create refused for a role that may not add the managed output carries: fixed
/// text, with the flow the request named as its one variable part.
fn denied_message(flow_arn: &str) -> String {
    format!("{flow_arn} does not have the rights to ManagedAddOutput on your MediaConnect flows.")
}

/// An input owns one managed output on each flow it names, and none on any other — through the
/// create that names them, the update that stops naming one, and the delete that gives every
/// one up.
#[tokio::test]
async fn a_media_connect_input_owns_one_managed_output_per_flow_it_names() {
    let emulator = emulator();
    // Three flows: the rows below name one, two, and never the third, so "an output per named
    // flow" is observable rather than "an output on every flow of the account".
    let (first_flow, first_configured) = emulator.create_flow("flow-first").await;
    let (second_flow, second_configured) = emulator.create_flow("flow-second").await;
    let (spare_flow, _) = emulator.create_flow("flow-spare").await;
    let role = emulator
        .role_allowing("MediaLiveManagedFlows", allow(&[MANAGED_ADD_OUTPUT], &["*"]))
        .await;

    // Row 1: one flow. Row 2: two flows, the second of which is also named by nobody else.
    let rows: [(&str, &str, Vec<&str>); 2] = [
        ("one flow", "in-one", vec![first_flow.as_str()]),
        (
            "two flows",
            "in-two",
            vec![first_flow.as_str(), second_flow.as_str()],
        ),
    ];

    let mut created: Vec<(&str, String, Vec<&str>)> = Vec::new();
    for (case, name, flows) in &rows {
        let (status, code, body) = emulator.create_input(name, flows, &role).await;
        assert_eq!(
            (status, code.as_deref(), body["input"]["state"].as_str()),
            (201, None, Some("DETACHED")),
            "case {case:?}: CreateInput expected a 201 DETACHED input, got {status} {code:?}: \
             {body}"
        );
        let input_arn = body["input"]["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the created input carries its ARN: {body}"))
            .to_string();
        created.push((case, input_arn, flows.clone()));
    }

    // Every named flow carries exactly one output naming the input that named it, and the
    // output a request configured is still there beside it.
    for (case, input_arn, flows) in &created {
        for flow_arn in flows {
            let managed = emulator.managed_outputs(case, flow_arn).await;
            let named: Vec<&String> = managed
                .iter()
                .filter(|(named_input, _)| named_input == input_arn)
                .map(|(named_input, _)| named_input)
                .collect();
            assert_eq!(
                named,
                vec![input_arn],
                "case {case:?}: flow {flow_arn} names exactly the input that named it, got \
                 {managed:?}"
            );
        }
    }
    assert!(
        emulator
            .flow_lists_output("one flow", &first_flow, &first_configured)
            .await,
        "case \"one flow\": the output the request configured survives the managed add"
    );
    let spare = emulator.managed_outputs("two flows", &spare_flow).await;
    assert!(
        spare.is_empty(),
        "a flow no input names carries no managed output, got {spare:?}"
    );

    // The second input's two outputs are DISTINCT resources, one per flow.
    let two_flow_input = created[1].1.clone();
    let on_first: Vec<String> = emulator
        .managed_outputs("two flows", &first_flow)
        .await
        .into_iter()
        .filter(|(input, _)| input == &two_flow_input)
        .map(|(_, output)| output)
        .collect();
    let on_second: Vec<String> = emulator
        .managed_outputs("two flows", &second_flow)
        .await
        .into_iter()
        .filter(|(input, _)| input == &two_flow_input)
        .map(|(_, output)| output)
        .collect();
    assert_ne!(
        on_first, on_second,
        "case \"two flows\": each flow holds its own output for the input, got {on_first:?} and \
         {on_second:?}"
    );

    // An update that stops naming the second flow gives THAT flow's output up and leaves the
    // first flow's exactly as it was, ARN included.
    let kept = on_first
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case \"two flows\": the first flow holds an output"));
    let two_flow_id = {
        let (status, code, listed) = emulator.medialive("GET", INPUTS, None).await;
        assert_eq!(
            (status, code.as_deref()),
            (200, None),
            "ListInputs expected 200, got {status} {code:?}: {listed}"
        );
        listed["inputs"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .find(|input| input["arn"].as_str() == Some(two_flow_input.as_str()))
            .and_then(|input| input["id"].as_str().map(ToString::to_string))
            .unwrap_or_else(|| panic!("the listing holds the two-flow input: {listed}"))
    };
    let (status, code, updated) = emulator
        .medialive(
            "PUT",
            &format!("{INPUTS}/{two_flow_id}"),
            Some(json!({ "mediaConnectFlows": [{ "flowArn": first_flow }] })),
        )
        .await;
    assert_eq!(
        (status, code.as_deref()),
        (200, None),
        "case \"two flows\": UpdateInput expected 200, got {status} {code:?}: {updated}"
    );
    let on_first: Vec<String> = emulator
        .managed_outputs("two flows", &first_flow)
        .await
        .into_iter()
        .filter(|(input, _)| input == &two_flow_input)
        .map(|(_, output)| output)
        .collect();
    assert_eq!(
        on_first,
        vec![kept.clone()],
        "case \"two flows\": the flow the update still names keeps the same output, got \
         {on_first:?}"
    );
    let on_second = emulator.managed_outputs("two flows", &second_flow).await;
    assert!(
        !on_second
            .iter()
            .any(|(input, _)| input == &two_flow_input),
        "case \"two flows\": the flow the update stopped naming gave its output up, got \
         {on_second:?}"
    );
    assert!(
        emulator
            .flow_lists_output("two flows", &second_flow, &second_configured)
            .await,
        "case \"two flows\": the output the request configured survives the managed remove"
    );

    // A list longer than the pipelines the input can ingest through is refused outright, so
    // the per-flow work a named flow costs is bounded by the rule rather than by the request.
    let (status, code, refused) = emulator
        .create_input(
            "in-too-many",
            &[
                first_flow.as_str(),
                second_flow.as_str(),
                spare_flow.as_str(),
            ],
            &role,
        )
        .await;
    assert_eq!(
        (status, code.as_deref(), refused["message"].as_str()),
        (
            400,
            Some("BadRequestException"),
            Some("At least one flow and at most two flows required"),
        ),
        "an input naming more flows than it has pipelines is refused, got {status} {code:?}: \
         {refused}"
    );
    let spare = emulator.managed_outputs("too many flows", &spare_flow).await;
    assert!(
        spare.is_empty(),
        "the refused create added no output to any flow it named, got {spare:?}"
    );

    // And the delete gives every output the input owned up, leaving the flow in the status a
    // flow that was never started reads.
    for (case, input_arn, _) in &created {
        let (status, code, listed) = emulator.medialive("GET", INPUTS, None).await;
        assert_eq!(
            (status, code.as_deref()),
            (200, None),
            "case {case:?}: ListInputs expected 200, got {status} {code:?}: {listed}"
        );
        let input_id = listed["inputs"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .find(|input| input["arn"].as_str() == Some(input_arn.as_str()))
            .and_then(|input| input["id"].as_str().map(ToString::to_string))
            .unwrap_or_else(|| panic!("case {case:?}: the listing holds the input: {listed}"));
        let (status, code, deleted) = emulator
            .medialive("DELETE", &format!("{INPUTS}/{input_id}"), None)
            .await;
        assert_eq!(
            (status, code.as_deref()),
            (200, None),
            "case {case:?}: DeleteInput expected 200, got {status} {code:?}: {deleted}"
        );
    }
    for (case, flow_arn, configured) in [
        ("one flow", &first_flow, &first_configured),
        ("two flows", &second_flow, &second_configured),
    ] {
        let managed = emulator.managed_outputs(case, flow_arn).await;
        assert!(
            managed.is_empty(),
            "case {case:?}: a deleted input leaves no managed output on {flow_arn}, got \
             {managed:?}"
        );
        let flow = emulator.described_flow(case, flow_arn).await;
        assert_eq!(
            flow["status"].as_str(),
            Some("STANDBY"),
            "case {case:?}: the flow reads the status of a flow that is not running, got {flow}"
        );
        assert!(
            emulator.flow_lists_output(case, flow_arn, configured).await,
            "case {case:?}: the output the request configured outlives every managed one"
        );
    }
}

/// The managed output is added only where the role's permissions allow the action on the flow,
/// and the refusal creates nothing.
#[tokio::test]
async fn the_managed_output_is_added_only_where_the_role_allows_the_action() {
    let emulator = emulator();
    let (flow_arn, _) = emulator.create_flow("flow-rights").await;
    let (other_flow, _) = emulator.create_flow("flow-other").await;

    // The rows differ in the ACTION, the RESOURCE and the EFFECT the role's one policy states.
    // Each is an independent role, so one row's grant cannot decide another's.
    let rows: [(&str, &str, Value, bool); 6] = [
        (
            "the action on every resource",
            "RoleOnEverything",
            allow(&[MANAGED_ADD_OUTPUT], &["*"]),
            true,
        ),
        (
            "every action of the service",
            "RoleOnEveryAction",
            allow(&["mediaconnect:*"], &["*"]),
            true,
        ),
        (
            "the action on this flow alone",
            "RoleOnThisFlow",
            allow(&[MANAGED_ADD_OUTPUT], &[flow_arn.as_str()]),
            true,
        ),
        (
            "another managed action only",
            "RoleOnDescribeOnly",
            allow(&[MANAGED_DESCRIBE_FLOW], &["*"]),
            false,
        ),
        (
            "the action on another flow only",
            "RoleOnAnotherFlow",
            allow(&[MANAGED_ADD_OUTPUT], &[other_flow.as_str()]),
            false,
        ),
        (
            "the action denied beside a grant",
            "RoleDenyingTheAction",
            json!([
                { "Effect": "Allow", "Action": ["mediaconnect:*"], "Resource": ["*"] },
                { "Effect": "Deny", "Action": [MANAGED_ADD_OUTPUT], "Resource": ["*"] },
            ]),
            false,
        ),
    ];

    let mut describe_only_role = String::new();
    for (case, role_name, statements, allowed) in rows {
        let role = emulator.role_allowing(role_name, statements).await;
        if role_name == "RoleOnDescribeOnly" {
            describe_only_role = role.clone();
        }
        let name = format!("in-{role_name}");
        // What the flow holds BEFORE this row's create, so a refusal is asserted to have
        // changed nothing rather than to have changed nothing visible.
        let before = emulator.managed_outputs(case, &flow_arn).await;
        let (status, code, body) = emulator
            .create_input(&name, &[flow_arn.as_str()], &role)
            .await;
        if allowed {
            assert_eq!(
                (status, code.as_deref()),
                (201, None),
                "case {case:?}: CreateInput expected 201, got {status} {code:?}: {body}"
            );
            let input_arn = body["input"]["arn"].as_str().unwrap_or_default().to_string();
            let managed = emulator.managed_outputs(case, &flow_arn).await;
            assert!(
                managed.iter().any(|(input, _)| input == &input_arn),
                "case {case:?}: the flow names the input the allowed create made, got {managed:?}"
            );
        } else {
            assert_eq!(
                (status, code.as_deref(), body["message"].as_str()),
                (
                    409,
                    Some("ConflictException"),
                    Some(denied_message(&flow_arn).as_str()),
                ),
                "case {case:?}: CreateInput expected the modelled conflict naming the flow, got \
                 {status} {code:?}: {body}"
            );
            assert_eq!(
                emulator.inputs_named(case, &name).await,
                0,
                "case {case:?}: a refused create leaves no input named {name:?}"
            );
            let managed = emulator.managed_outputs(case, &flow_arn).await;
            assert_eq!(
                managed, before,
                "case {case:?}: a refused create adds no output to the flow, got {managed:?}"
            );
        }
    }

    // Granting the missing action makes the IDENTICAL request succeed, and the managed output
    // appears: the refusal was about the permissions and nothing else.
    emulator
        .grant(
            "RoleOnDescribeOnly",
            "managed-add-output",
            allow(&[MANAGED_ADD_OUTPUT], &["*"]),
        )
        .await;
    let (status, code, body) = emulator
        .create_input(
            "in-RoleOnDescribeOnly",
            &[flow_arn.as_str()],
            &describe_only_role,
        )
        .await;
    assert_eq!(
        (status, code.as_deref()),
        (201, None),
        "once the action is granted the same request is served, got {status} {code:?}: {body}"
    );
    let input_arn = body["input"]["arn"].as_str().unwrap_or_default().to_string();
    let managed = emulator.managed_outputs("granted afterwards", &flow_arn).await;
    assert!(
        managed.iter().any(|(input, _)| input == &input_arn),
        "once the action is granted the managed output appears, got {managed:?}"
    );
}

/// No request of MediaConnect removes the managed output: it goes when the input that asked for
/// it does, and the outputs a request configured stay removable.
#[tokio::test]
async fn a_managed_output_is_not_removable_by_a_media_connect_request() {
    let emulator = emulator();
    let case = "a managed output";
    let (flow_arn, configured) = emulator.create_flow("flow-guarded").await;
    let role = emulator
        .role_allowing("RoleGuarding", allow(&[MANAGED_ADD_OUTPUT], &["*"]))
        .await;
    let (status, code, body) = emulator
        .create_input("in-guarded", &[flow_arn.as_str()], &role)
        .await;
    assert_eq!(
        (status, code.as_deref()),
        (201, None),
        "case {case:?}: CreateInput expected 201, got {status} {code:?}: {body}"
    );
    let managed = emulator.managed_outputs(case, &flow_arn).await;
    let (_, managed_output) = managed
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the flow holds the managed output"));

    let (status, code, refused) = emulator
        .mediaconnect(
            "DELETE",
            &format!("{FLOWS}/{flow_arn}/outputs/{managed_output}"),
            None,
        )
        .await;
    assert_eq!(
        (status, code.as_deref()),
        (400, Some("BadRequestException")),
        "case {case:?}: RemoveFlowOutput is refused for the managed output, got {status} \
         {code:?}: {refused}"
    );
    assert!(
        emulator
            .flow_lists_output(case, &flow_arn, &managed_output)
            .await,
        "case {case:?}: the refused removal left the managed output on the flow"
    );

    // The output the request configured is removable by the request that addresses it.
    let (status, code, removed) = emulator
        .mediaconnect(
            "DELETE",
            &format!("{FLOWS}/{flow_arn}/outputs/{configured}"),
            None,
        )
        .await;
    assert_eq!(
        (status, code.as_deref()),
        (202, None),
        "case {case:?}: RemoveFlowOutput is accepted for the configured output, got {status} \
         {code:?}: {removed}"
    );
}
