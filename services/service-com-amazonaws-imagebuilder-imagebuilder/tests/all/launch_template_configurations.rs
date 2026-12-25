// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the Amazon EC2 launch templates a distribution configuration
//! points at.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is what a
//! signed AWS SDK request observes. The emulator's own Amazon EC2 is mounted beside imagebuilder
//! on one engine, exactly the way the assembled emulator runs them, so the launch template a
//! lookup is answered from is the one an `ec2:CreateLaunchTemplate` really created, and one that
//! was deleted through `ec2:DeleteLaunchTemplate` really is gone.
//!
//! The rules under test:
//!
//! * `launchTemplateConfigurations[].launchTemplateId` "identifies the Amazon EC2 launch
//!   template to use" (`smithy_query(query="shape",shape="LaunchTemplateConfiguration")`) — a
//!   resource of EC2 rather than of this service — so the id is resolved against EC2 before
//!   anything is written: an id EC2 reports no launch template for refuses the call HTTP 400
//!   under EC2's own `InvalidLaunchTemplateId.NotFound` class, naming the id the request
//!   carried, with nothing stored and nothing changed;
//! * `accountId` is "the account ID that this configuration applies to", which the service
//!   resolves when the request names none — so every stored configuration reads back with the
//!   account it applies to.
//!
//! The rows span what the rules generalise over: whether the template exists, whether its id was
//! ever minted, the position of the entry and of the configuration naming it, the target Region
//! of the entry, the account the configuration applies to, and which call — the create or the
//! update — carried the list.

use std::sync::Arc;

use serde_json::{json, Map, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

/// The Region every call here is signed for; the ARNs it creates carry it.
const REGION: &str = "us-west-2";

/// Another Region a configuration distributes to, so the rules are read per ENTRY rather than
/// only for the Region the request was signed for.
const OTHER_REGION: &str = "eu-central-1";

/// The canonical emulator account (`engine::EMULATOR_ACCOUNT_ID`) every ARN carries.
const ACCOUNT: &str = "000000000000";

/// An account that is not the caller's, so a configuration can apply to another one.
const OTHER_ACCOUNT: &str = "123456789012";

/// The error code Amazon EC2 answers for a launch template id it resolves no template for, which
/// is what Image Builder surfaces for a configuration naming one.
const LAUNCH_TEMPLATE_NOT_FOUND: &str = "InvalidLaunchTemplateId.NotFound";

/// The error this service reports a resource a read cannot find with
/// (`smithy_query(query="shape",shape="ResourceNotFoundException")`: a client error,
/// `@httpError` 404).
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// A launch template id in the form the member's own `@pattern` admits
/// (`^lt-[a-z0-9-_]{17}$`) that no mint of this emulator's EC2 ever produced.
const UNMINTED_LAUNCH_TEMPLATE_ID: &str = "lt-0f1e2d3c4b5a69788";

/// One emulator: imagebuilder and Amazon EC2 on a single shared engine behind the production
/// router — what `build_router` assembles, narrowed to the services under test.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_imagebuilder_imagebuilder::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        engine,
    ));
    router
}

/// An Amazon EC2 client over the router's own in-process callback, addressed to [`REGION`]: no
/// socket is opened and nothing leaves the process, and the endpoint below is only the address
/// that transport routes on.
fn ec2_client(router: &MultiServiceRouter) -> ::aws_sdk_ec2::Client {
    let callback = EmbeddedEmulator::from_router(router.clone());
    let config = ::aws_sdk_ec2::Config::builder()
        .behavior_version(::aws_sdk_ec2::config::BehaviorVersion::latest())
        .region(::aws_sdk_ec2::config::Region::new(REGION.to_string()))
        .endpoint_url(format!("https://ec2.{REGION}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(::aws_sdk_ec2::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_ec2::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_ec2::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_ec2::config::StalledStreamProtectionConfig::disabled())
        .build();
    ::aws_sdk_ec2::Client::from_conf(config)
}

/// Create a launch template named `name` through Amazon EC2's own API and answer the id EC2
/// minted for it.
async fn create_launch_template(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let answered = ec2_client(router)
        .create_launch_template()
        .launch_template_name(name)
        .launch_template_data(
            ::aws_sdk_ec2::types::RequestLaunchTemplateData::builder()
                // "You must specify at least one parameter for the launch template data."
                .instance_type(::aws_sdk_ec2::types::InstanceType::T3Micro)
                .build(),
        )
        .send()
        .await;
    answered
        .as_ref()
        .ok()
        .and_then(|output| output.launch_template())
        .and_then(|template| template.launch_template_id())
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected ec2:CreateLaunchTemplate to mint an id, got {answered:?}")
        })
        .to_string()
}

/// Delete the launch template `launch_template_id` through Amazon EC2's own API, and assert EC2
/// no longer resolves it.
async fn delete_launch_template(router: &MultiServiceRouter, case: &str, launch_template_id: &str) {
    let answered = ec2_client(router)
        .delete_launch_template()
        .launch_template_id(launch_template_id)
        .send()
        .await;
    assert!(
        answered.is_ok(),
        "case {case:?}: expected ec2:DeleteLaunchTemplate to delete {launch_template_id:?}, got \
         {answered:?}"
    );
    let read_back = ec2_client(router)
        .describe_launch_templates()
        .launch_template_ids(launch_template_id)
        .send()
        .await;
    assert!(
        read_back.is_err(),
        "case {case:?}: expected EC2 to resolve no template for the deleted \
         {launch_template_id:?}, got {read_back:?}"
    );
}

/// A request signed for `imagebuilder` in [`REGION`] — the signal the router routes on and the
/// handlers read the Region from.
fn request(method: &str, uri: &str, body: Option<&Value>) -> http::Request<bytes::Bytes> {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("imagebuilder.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDIMAGEBUILDER/20260101/{REGION}/imagebuilder/\
                 aws4_request, SignedHeaders=host, Signature=0000"
            ),
        );
    let payload = match body {
        Some(value) => {
            builder = builder.header("content-type", "application/json");
            bytes::Bytes::from(serde_json::to_vec(value).expect("serialize the request body"))
        }
        None => bytes::Bytes::new(),
    };
    builder.body(payload).expect("a well-formed test request")
}

/// Status and parsed body of one imagebuilder call; the error code is folded into the body as
/// `__type`, so the header and the body are read as one.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let response = router.dispatch(request(method, uri, body)).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let raw = response.into_body();
    let mut parsed: Value = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    if let (Some(error_type), Value::Object(map)) = (error_type, &mut parsed) {
        map.entry("__type")
            .or_insert_with(|| Value::String(error_type));
    }
    (status, parsed)
}

/// `CreateDistributionConfiguration` for `name` over `distributions`.
async fn create(router: &MultiServiceRouter, name: &str, distributions: &Value) -> (u16, Value) {
    let mut body = Map::new();
    body.insert("name".to_string(), json!(name));
    body.insert("clientToken".to_string(), json!(format!("create-{name}")));
    body.insert("distributions".to_string(), distributions.clone());
    call(
        router,
        "PUT",
        "/CreateDistributionConfiguration",
        Some(&Value::Object(body)),
    )
    .await
}

/// `UpdateDistributionConfiguration` replacing `arn`'s list with `distributions`.
async fn update(
    router: &MultiServiceRouter,
    arn: &str,
    token: &str,
    distributions: &Value,
) -> (u16, Value) {
    let body = json!({
        "distributionConfigurationArn": arn,
        "clientToken": token,
        "distributions": distributions.clone(),
    });
    call(router, "PUT", "/UpdateDistributionConfiguration", Some(&body)).await
}

/// `GetDistributionConfiguration` for `arn`.
async fn get_configuration(router: &MultiServiceRouter, arn: &str) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!("/GetDistributionConfiguration?distributionConfigurationArn={arn}"),
        None,
    )
    .await
}

/// The ARN a distribution configuration named `normalized` carries in [`REGION`].
fn configuration_arn(normalized: &str) -> String {
    format!("arn:aws:imagebuilder:{REGION}:{ACCOUNT}:distribution-configuration/{normalized}")
}

/// The error code a refusal carries, from `__type`.
fn error_code(case: &str, body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected an error shape, got {body}"))
        .rsplit(['#', '/'])
        .next()
        .expect("a non-empty error type")
        .to_string()
}

/// The `message` of a refusal.
fn error_message(case: &str, body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a message member in {body}"))
        .to_string()
}

/// One `distributions` entry distributing to `region` through the launch template
/// configurations `configurations`, each an id with the account the request names for it, if
/// any.
fn entry(region: &str, configurations: &[(&str, Option<&str>)]) -> Value {
    let configurations: Vec<Value> = configurations
        .iter()
        .map(|(launch_template_id, account)| {
            let mut configuration = Map::new();
            configuration.insert(
                "launchTemplateId".to_string(),
                json!(launch_template_id),
            );
            if let Some(account) = account {
                configuration.insert("accountId".to_string(), json!(account));
            }
            Value::Object(configuration)
        })
        .collect();
    json!({ "region": region, "launchTemplateConfigurations": configurations })
}

/// The launch template configurations a stored configuration reports, in order.
fn stored_configurations(case: &str, body: &Value) -> Vec<Value> {
    body.get("distributionConfiguration")
        .and_then(|configuration| configuration.get("distributions"))
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected stored distributions in {body}"))
        .iter()
        .flat_map(|entry| {
            entry
                .get("launchTemplateConfigurations")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        })
        .collect()
}

/// Which template a row names.
#[derive(Debug, Clone, Copy)]
enum Template {
    /// One EC2 holds: created and left in place.
    Held,
    /// One EC2 held and no longer does: created, then deleted.
    Deleted,
    /// An id of the modelled form that no mint of this EC2 ever produced.
    Unminted,
}

/// RULE: every launch template configuration of a distribution names a template Amazon EC2
/// resolves; an id EC2 reports no launch template for refuses the call HTTP 400
/// `InvalidLaunchTemplateId.NotFound`, naming that id, and stores nothing.
#[tokio::test]
async fn a_configuration_naming_a_template_ec2_does_not_hold_is_refused() {
    /// What one row expects of the create: it is accepted, or it is refused for the launch
    /// template at that position of the row's templates.
    #[derive(Debug, Clone, Copy)]
    enum Expected {
        Accepted,
        RefusedFor(usize),
    }

    // (case, the entries as (target Region, the configurations as (template, account)),
    //  what the create answers)
    type Row<'row> = (
        &'row str,
        &'row [(&'row str, &'row [(Template, Option<&'row str>)])],
        Expected,
    );
    let rows: &[Row<'_>] = &[
        (
            "one configuration naming a template EC2 holds",
            &[(REGION, &[(Template::Held, None)])],
            Expected::Accepted,
        ),
        (
            "a configuration naming a template deleted in EC2",
            &[(REGION, &[(Template::Deleted, None)])],
            Expected::RefusedFor(0),
        ),
        (
            "a configuration naming an id no mint ever produced",
            &[(REGION, &[(Template::Unminted, None)])],
            Expected::RefusedFor(0),
        ),
        (
            "the SECOND configuration of the entry naming a deleted template",
            &[(
                REGION,
                &[(Template::Held, None), (Template::Deleted, None)],
            )],
            Expected::RefusedFor(1),
        ),
        (
            "the second ENTRY naming a deleted template",
            &[
                (REGION, &[(Template::Held, None)]),
                (OTHER_REGION, &[(Template::Deleted, None)]),
            ],
            Expected::RefusedFor(1),
        ),
        (
            "an entry distributing to another Region through a template EC2 holds",
            &[(OTHER_REGION, &[(Template::Held, None)])],
            Expected::Accepted,
        ),
        (
            "a configuration of the calling account, named in full",
            &[(REGION, &[(Template::Deleted, Some(ACCOUNT))])],
            Expected::RefusedFor(0),
        ),
        (
            "a configuration applying to ANOTHER account, whose templates this account cannot \
             read",
            &[(REGION, &[(Template::Deleted, Some(OTHER_ACCOUNT))])],
            Expected::Accepted,
        ),
    ];

    for (index, (case, entries, expected)) in rows.iter().enumerate() {
        let router = emulator();
        // The ids this row names, minted (and where the row says so, deleted) in EC2 before the
        // create runs, in the order the row lists them.
        let mut ids: Vec<String> = Vec::new();
        for (position, (_, configurations)) in entries.iter().enumerate() {
            for (template, _) in configurations.iter() {
                let id = match template {
                    Template::Unminted => UNMINTED_LAUNCH_TEMPLATE_ID.to_string(),
                    Template::Held | Template::Deleted => {
                        let name = format!("template-{index}-{position}-{}", ids.len());
                        create_launch_template(&router, case, &name).await
                    }
                };
                if matches!(template, Template::Deleted) {
                    delete_launch_template(&router, case, &id).await;
                }
                ids.push(id);
            }
        }

        let mut named = ids.iter();
        let distributions: Vec<Value> = entries
            .iter()
            .map(|(region, configurations)| {
                let configurations: Vec<(&str, Option<&str>)> = configurations
                    .iter()
                    .map(|(_, account)| {
                        (
                            named.next().expect("one id per configuration").as_str(),
                            *account,
                        )
                    })
                    .collect();
                entry(region, &configurations)
            })
            .collect();

        let name = format!("launch-template-case-{index}");
        let (status, body) = create(&router, &name, &json!(distributions)).await;
        match expected {
            Expected::Accepted => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the create to be accepted, got {status} with {body}"
                );
            }
            Expected::RefusedFor(position) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400, got {status} with {body}"
                );
                let actual_code = error_code(case, &body);
                assert_eq!(
                    actual_code, LAUNCH_TEMPLATE_NOT_FOUND,
                    "case {case:?}: expected the error code {LAUNCH_TEMPLATE_NOT_FOUND:?}, got \
                     {actual_code:?} with {body}"
                );
                let named_id = &ids[*position];
                let expected_message = format!(
                    "The specified launch template, with template ID {named_id}, does not exist."
                );
                let actual_message = error_message(case, &body);
                assert_eq!(
                    actual_message, expected_message,
                    "case {case:?}: expected the message {expected_message:?}, got \
                     {actual_message:?}"
                );
                // Nothing was stored: the name's own ARN resolves to no configuration.
                let (read_status, read_body) =
                    get_configuration(&router, &configuration_arn(&name)).await;
                assert_eq!(
                    read_status, 404,
                    "case {case:?}: expected the refused name to hold no configuration, got \
                     {read_status} with {read_body}"
                );
                let read_code = error_code(case, &read_body);
                assert_eq!(
                    read_code, RESOURCE_NOT_FOUND,
                    "case {case:?}: expected {RESOURCE_NOT_FOUND:?} for the refused name, got \
                     {read_code:?} with {read_body}"
                );
            }
        }
    }
}

/// RULE: a stored launch template configuration reports the account it applies to — the one the
/// request named, and the calling account when the request named none — however the list was
/// written.
#[tokio::test]
async fn a_stored_configuration_reports_the_account_it_applies_to() {
    // (case, the account the request names, the account the stored configuration applies to)
    let rows: &[(&str, Option<&str>, &str)] = &[
        ("no account at all", None, ACCOUNT),
        ("the calling account", Some(ACCOUNT), ACCOUNT),
        ("another account", Some(OTHER_ACCOUNT), OTHER_ACCOUNT),
    ];

    for (index, (case, named, expected)) in rows.iter().enumerate() {
        let router = emulator();
        let held = create_launch_template(&router, case, &format!("account-case-{index}")).await;
        let name = format!("launch-template-account-case-{index}");
        let (status, body) = create(
            &router,
            &name,
            &json!([entry(REGION, &[(held.as_str(), *named)])]),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to be accepted, got {status} with {body}"
        );

        let arn = configuration_arn(&name);
        let (read_status, read_body) = get_configuration(&router, &arn).await;
        assert_eq!(
            read_status, 200,
            "case {case:?}: expected the configuration to read back, got {read_status} with \
             {read_body}"
        );
        let stored = stored_configurations(case, &read_body);
        assert_eq!(
            stored.len(),
            1,
            "case {case:?}: expected one stored launch template configuration, got {stored:?}"
        );
        let actual = stored[0].get("accountId").and_then(Value::as_str);
        assert_eq!(
            actual,
            Some(*expected),
            "case {case:?}: expected the stored configuration to apply to {expected:?}, got \
             {actual:?} in {:?}",
            stored[0]
        );
        let actual_id = stored[0].get("launchTemplateId").and_then(Value::as_str);
        assert_eq!(
            actual_id,
            Some(held.as_str()),
            "case {case:?}: expected the stored configuration to name {held:?}, got {actual_id:?}"
        );

        // An UPDATE writes the list the same way: a replacement naming no account applies to the
        // calling account too.
        let replacement = create_launch_template(&router, case, &format!("account-update-{index}"))
            .await;
        let (update_status, update_body) = update(
            &router,
            &arn,
            &format!("update-{index}"),
            &json!([entry(REGION, &[(replacement.as_str(), None)])]),
        )
        .await;
        assert_eq!(
            update_status, 200,
            "case {case:?}: expected the update to be accepted, got {update_status} with \
             {update_body}"
        );
        let (_, updated_body) = get_configuration(&router, &arn).await;
        let updated = stored_configurations(case, &updated_body);
        let updated_account = updated
            .first()
            .and_then(|configuration| configuration.get("accountId"))
            .and_then(Value::as_str);
        assert_eq!(
            updated_account,
            Some(ACCOUNT),
            "case {case:?}: expected the replaced configuration to apply to {ACCOUNT:?}, got \
             {updated_account:?} in {updated:?}"
        );
    }
}

/// RULE: an UPDATE resolves its replacement list against Amazon EC2 the way a create does, and a
/// refused update leaves the stored configuration exactly as it was.
#[tokio::test]
async fn an_update_naming_a_template_ec2_does_not_hold_is_refused() {
    let case = "an update naming a template deleted in EC2";
    let router = emulator();
    let held = create_launch_template(&router, case, "update-held").await;
    let name = "launch-template-update";
    let (status, body) = create(
        &router,
        name,
        &json!([entry(REGION, &[(held.as_str(), None)])]),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the create to be accepted, got {status} with {body}"
    );

    let gone = create_launch_template(&router, case, "update-deleted").await;
    delete_launch_template(&router, case, &gone).await;
    let arn = configuration_arn(name);
    let (update_status, update_body) = update(
        &router,
        &arn,
        "update-refused",
        &json!([entry(REGION, &[(gone.as_str(), None)])]),
    )
    .await;
    assert_eq!(
        update_status, 400,
        "case {case:?}: expected HTTP 400, got {update_status} with {update_body}"
    );
    let actual_code = error_code(case, &update_body);
    assert_eq!(
        actual_code, LAUNCH_TEMPLATE_NOT_FOUND,
        "case {case:?}: expected the error code {LAUNCH_TEMPLATE_NOT_FOUND:?}, got {actual_code:?} \
         with {update_body}"
    );
    let expected_message =
        format!("The specified launch template, with template ID {gone}, does not exist.");
    let actual_message = error_message(case, &update_body);
    assert_eq!(
        actual_message, expected_message,
        "case {case:?}: expected the message {expected_message:?}, got {actual_message:?}"
    );

    // The stored configuration still names the template the create wrote.
    let (_, read_body) = get_configuration(&router, &arn).await;
    let stored = stored_configurations(case, &read_body);
    let stored_id = stored
        .first()
        .and_then(|configuration| configuration.get("launchTemplateId"))
        .and_then(Value::as_str);
    assert_eq!(
        stored_id,
        Some(held.as_str()),
        "case {case:?}: expected the refused update to leave {held:?} stored, got {stored_id:?} \
         in {stored:?}"
    );
}
