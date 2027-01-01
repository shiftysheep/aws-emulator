// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the requests this API REFUSES rather than serves, driven over the wire
//! the service actually speaks — `ec2Query`, through the crate's shared [`super::ec2_query`]
//! harness.
//!
//! Every rule here is one a client written against AWS relies on to catch its own malformed or
//! unsupported request: the call is refused with a client error and NOTHING is stored, where
//! this emulator used to answer HTTP 200 and mutate state.
//!
//! The rules under test are:
//!
//! 1. a `CreateTags` tag whose `Value` member the request did not SEND is refused — the empty
//!    string is what "specify the parameter with no value" asks for, so a request that sends no
//!    parameter asked for nothing — while one sent WITH no text stores the empty string;
//! 2. a tag key the instance metadata service could not publish (one carrying whitespace)
//!    cannot be added to an instance whose instance metadata tags are enabled, each of whose
//!    tag keys becomes a metadata path;
//! 3. an Elastic IP address named by INSTANCE id needs that instance to have exactly one
//!    attached network interface: an instance holding several leaves the choice undefined, so
//!    the interface has to be named instead;
//! 4. one AMI-copy `ClientToken` names the ONE request it was spent on: a repeat of that
//!    request answers the image the first call minted, and the same token carrying any
//!    different parameter is an `IdempotentParameterMismatch`;
//! 5. a launch TEMPLATE's user data is the base64 TEXT of a document, so text the base64 codec
//!    cannot read is refused by both creates of one rather than stored for a launch that could
//!    never decode it;
//! 6. a fleet's launch template specification must name a `Version` — "you must specify a
//!    value, otherwise the request fails";
//! 7. an idempotency token is at most 64 ASCII characters, whatever operation carries one;
//! 8. a Network Access Scope whose analyses still stand is not deleted: the analyses go first.
//!
//! Each table row is a distinct input along what its rule generalises over — which member is
//! sent and whether it carries text, which characters a key holds, how many interfaces an
//! instance has, which member of a replayed request differs, which operation carries the value,
//! and each length around the published bound — so no one recorded call is the specification.

use std::collections::BTreeSet;

use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, ImageSpec, AccessScopePaths,
    IDEMPOTENT_PARAMETER_MISMATCH, INVALID_PARAMETER_VALUE,
    MAX_CLIENT_TOKEN_CHARS, MISSING_PARAMETER,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, emulator, error_code, error_message, tag_report};
use super::wire::{param, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The image every launch here uses: `RunInstances` only needs an id that resolves.
const AMI: &str = "ami-0123456789abcdef0";

/// One AMI of the calling account, written through the store's own one image writer — what a
/// register answers with — so the launch templates below name an image this account really
/// holds, which is what their `ImageId` screen resolves.
fn held_image(engine: &engine::InMemoryEngine, name: &str) -> String {
    engine.state::<Ec2State>().lock().insert_image(ImageSpec {
        name: name.to_string(),
        description: format!("the suite's {name}"),
        ..ImageSpec::default()
    })
}

/// The base64 text of a tiny shell program — user data a launch really can carry.
const BASE64_USER_DATA: &str = "IyEvYmluL3NoCmVjaG8gaGkK";

/// One `action` call carrying `params`, as its HTTP status and XML body.
async fn api(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// One `action` call that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = api(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// Launch one instance and answer its id, with `extra` beside the members every launch states.
async fn launch(case: &str, router: &MultiServiceRouter, extra: &[Param]) -> String {
    let mut params = vec![
        param("ImageId", AMI),
        param("MinCount", "1"),
        param("MaxCount", "1"),
    ];
    params.extend_from_slice(extra);
    let body = ok(case, router, "RunInstances", &params).await;
    element(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances must report its instance: {body}"))
}

/// The tags `DescribeTags` reports for `resource_id`, as `(key, value)` pairs.
async fn tags_of(
    router: &MultiServiceRouter,
    case: &str,
    resource_id: &str,
) -> BTreeSet<(String, String)> {
    tag_report(router, REGION, case, resource_id)
        .await
        .into_iter()
        .map(|(_, _, key, value)| (key, value))
        .collect()
}

// ---------------------------------------------------------------------------
// RULE 1: a tag value the request did not send
// ---------------------------------------------------------------------------

/// The sentence EC2 answers a `CreateTags` whose tag carries no `Value` member at all with.
const NULL_TAG_VALUE_MESSAGE: &str = "Tag value cannot be null. Use empty string instead.";

/// RULE 1: a tag whose `Value` member is not SENT is refused and stores nothing, while one sent
/// with no text stores the empty string. The rows differ in what the request sends for the
/// value, and the table is driven on two kinds of resource, so the rule is about the request
/// rather than about one resource.
#[tokio::test]
async fn a_tag_value_the_request_never_sent_is_refused_while_an_empty_one_is_stored() {
    /// `(case, the value sent for the one tag, the pair the resource must end up holding)`
    type Row = (&'static str, Option<&'static str>, Option<(&'static str, &'static str)>);
    let rows: [Row; 3] = [
        (
            "a tag whose value member is not sent at all",
            None,
            None,
        ),
        (
            "a tag whose value member is sent with no text",
            Some(""),
            Some(("suite", "")),
        ),
        (
            "a tag whose value member carries text",
            Some("stored"),
            Some(("suite", "stored")),
        ),
    ];

    for (case, sent, expected) in rows {
        let (router, _engine) = emulator();
        // Two kinds of resource, so the rule is shown to be about the REQUEST: an instance,
        // which the launch mints, and the VPC its subnet sits in.
        let instance_id = launch(case, &router, &[]).await;
        let vpc_body = ok(case, &router, "CreateVpc", &[param("CidrBlock", "10.9.0.0/16")]).await;
        let vpc_id = element(&vpc_body, "vpcId")
            .unwrap_or_else(|| panic!("case {case:?}: CreateVpc must report its VPC: {vpc_body}"));

        for resource_id in [instance_id.as_str(), vpc_id.as_str()] {
            let mut params = vec![
                param("ResourceId.1", resource_id),
                param("Tag.1.Key", "suite"),
            ];
            if let Some(value) = sent {
                params.push(param("Tag.1.Value", value));
            }
            let (status, body) = api(&router, "CreateTags", &params).await;
            match expected {
                None => {
                    assert_eq!(
                        status, 400,
                        "case {case:?} on {resource_id}: expected a refusal, got {status} with \
                         body {body}"
                    );
                    assert_eq!(
                        error_code(&body),
                        INVALID_PARAMETER_VALUE,
                        "case {case:?} on {resource_id}: expected \
                         {INVALID_PARAMETER_VALUE}, got body {body}"
                    );
                    assert_eq!(
                        error_message(&body),
                        NULL_TAG_VALUE_MESSAGE,
                        "case {case:?} on {resource_id}: expected the null-value sentence, got \
                         body {body}"
                    );
                }
                Some(_) => assert_eq!(
                    status, 200,
                    "case {case:?} on {resource_id}: expected HTTP 200, got {status} with body \
                     {body}"
                ),
            }
            let held = tags_of(&router, case, resource_id).await;
            let wanted: BTreeSet<(String, String)> = expected
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .into_iter()
                .collect();
            assert_eq!(
                held, wanted,
                "case {case:?} on {resource_id}: expected the resource to hold {wanted:?}, got \
                 {held:?}"
            );
        }
    }
}

/// RULE 1: one entry of a BATCH carrying no value refuses the whole call: a request is served
/// whole or not at all, so the tag beside it is not stored either.
#[tokio::test]
async fn one_tag_with_no_value_refuses_the_whole_batch() {
    let case = "a batch whose second tag sends no value";
    let (router, _engine) = emulator();
    let instance_id = launch(case, &router, &[]).await;

    let (status, body) = api(
        &router,
        "CreateTags",
        &[
            param("ResourceId.1", &instance_id),
            param("Tag.1.Key", "first"),
            param("Tag.1.Value", "kept"),
            param("Tag.2.Key", "second"),
        ],
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected a refusal, got {status} with body {body}"
    );
    let held = tags_of(&router, case, &instance_id).await;
    assert!(
        held.is_empty(),
        "case {case:?}: a refused batch must store neither tag, got {held:?}"
    );
}

// ---------------------------------------------------------------------------
// RULE 2: a tag key the instance metadata service cannot publish
// ---------------------------------------------------------------------------

/// RULE 2: with instance metadata tags ENABLED, a tag key carrying whitespace is refused and
/// nothing is stored; every other key, and a VALUE carrying whitespace, are stored as before —
/// and the same key is accepted on an instance whose metadata tags are off.
///
/// The keys span what the rule generalises over: where the whitespace sits, which whitespace it
/// is, a key made of every punctuation character such an instance's metadata can publish, and
/// one carrying a character it cannot.
#[tokio::test]
async fn a_tag_key_that_cannot_be_a_metadata_path_is_refused_on_an_instance_that_publishes_tags() {
    /// `(case, the tag's key, its value, whether an instance publishing its tags takes it)`
    type Row = (&'static str, &'static str, &'static str, bool);
    let rows: [Row; 7] = [
        ("a key with a space inside it", "has a space", "v", false),
        ("a key with a trailing space", "trailing ", "v", false),
        ("a key with a leading space", " leading", "v", false),
        (
            // The set the refusal itself names: letters, numbers and `+ - = . _ : @`.
            "a key of every punctuation the metadata can publish",
            "k+-=._:@",
            "v",
            true,
        ),
        (
            "a key carrying a character the metadata cannot publish",
            "a/slash",
            "v",
            false,
        ),
        ("a plain key", "Name", "v", true),
        ("a VALUE with a space, which is no path", "Name", "a value", true),
    ];

    for (case, key, value, publishable) in rows {
        let (router, _engine) = emulator();
        // The same key on two instances: one that publishes its tags in its metadata and one
        // that does not. "Default: disabled" (`InstanceMetadataOptionsRequest$InstanceMetadataTags`),
        // so the second instance names the option nowhere.
        let publishing = launch(
            case,
            &router,
            &[param("MetadataOptions.InstanceMetadataTags", "enabled")],
        )
        .await;
        let private = launch(case, &router, &[]).await;

        let (status, body) = api(
            &router,
            "CreateTags",
            &[
                param("ResourceId.1", &publishing),
                param("Tag.1.Key", key),
                param("Tag.1.Value", value),
            ],
        )
        .await;
        let held = tags_of(&router, case, &publishing).await;
        if publishable {
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} with body {body}"
            );
            assert_eq!(
                held,
                BTreeSet::from([(key.to_string(), value.to_string())]),
                "case {case:?}: expected the tag stored, got {held:?}"
            );
        } else {
            assert_eq!(
                status, 400,
                "case {case:?}: expected a refusal, got {status} with body {body}"
            );
            assert_eq!(
                error_code(&body),
                INVALID_PARAMETER_VALUE,
                "case {case:?}: expected {INVALID_PARAMETER_VALUE}, got body {body}"
            );
            assert!(
                held.is_empty(),
                "case {case:?}: a refused tag must not be stored, got {held:?}"
            );
        }

        // The option is what forbids the key: the same tag on an instance that publishes none
        // of its tags is stored whatever the key carries.
        let (status, body) = api(
            &router,
            "CreateTags",
            &[
                param("ResourceId.1", &private),
                param("Tag.1.Key", key),
                param("Tag.1.Value", value),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: an instance that publishes no tags must take the key, got {status} \
             with body {body}"
        );
        let held = tags_of(&router, case, &private).await;
        assert_eq!(
            held,
            BTreeSet::from([(key.to_string(), value.to_string())]),
            "case {case:?}: expected the tag stored on the instance that publishes none, got \
             {held:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// RULE 3: an address named by an instance that holds several interfaces
// ---------------------------------------------------------------------------

/// RULE 3: `AssociateAddress` by `InstanceId` needs the instance to have exactly one attached
/// network interface. One interface is served; a second one makes the same request a refusal,
/// and naming the INTERFACE instead is served again — so what changed is the instance's
/// interfaces and not the address or the account.
#[tokio::test]
async fn an_address_named_by_an_instance_needs_that_instance_to_have_one_interface() {
    let case = "an instance that gains a second network interface";
    let (router, _engine) = emulator();
    let instance_id = launch(case, &router, &[]).await;

    // The subnet the launch placed the instance in: the second interface is attached in it, so
    // the instance really is multi-homed in one network.
    let described = ok(
        case,
        &router,
        "DescribeInstances",
        &[param("InstanceId.1", &instance_id)],
    )
    .await;
    let subnet_id = element(&described, "subnetId")
        .unwrap_or_else(|| panic!("case {case:?}: the launch must report its subnet: {described}"));

    let first = ok(case, &router, "AllocateAddress", &[]).await;
    let first_allocation = element(&first, "allocationId")
        .unwrap_or_else(|| panic!("case {case:?}: AllocateAddress must mint an id: {first}"));

    // One interface: the instance id names it, so the association is made.
    let served = ok(
        case,
        &router,
        "AssociateAddress",
        &[
            param("AllocationId", &first_allocation),
            param("InstanceId", &instance_id),
        ],
    )
    .await;
    assert!(
        element(&served, "associationId").is_some(),
        "case {case:?}: the association must be reported, got {served}"
    );

    // A second interface, attached at the next device index.
    let created = ok(
        case,
        &router,
        "CreateNetworkInterface",
        &[param("SubnetId", &subnet_id)],
    )
    .await;
    let interface_id = element(&created, "networkInterfaceId").unwrap_or_else(|| {
        panic!("case {case:?}: CreateNetworkInterface must report its interface: {created}")
    });
    ok(
        case,
        &router,
        "AttachNetworkInterface",
        &[
            param("NetworkInterfaceId", &interface_id),
            param("InstanceId", &instance_id),
            param("DeviceIndex", "1"),
        ],
    )
    .await;

    let second = ok(case, &router, "AllocateAddress", &[]).await;
    let second_allocation = element(&second, "allocationId")
        .unwrap_or_else(|| panic!("case {case:?}: AllocateAddress must mint an id: {second}"));

    let (status, body) = api(
        &router,
        "AssociateAddress",
        &[
            param("AllocationId", &second_allocation),
            param("InstanceId", &instance_id),
        ],
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: an instance with two interfaces must not be named, got {status} with \
         body {body}"
    );
    assert_eq!(
        error_code(&body),
        "InvalidInstanceID",
        "case {case:?}: expected InvalidInstanceID, got body {body}"
    );
    assert!(
        error_message(&body).contains(&instance_id),
        "case {case:?}: the refusal must name the instance, got {}",
        error_message(&body)
    );
    let addresses = ok(
        case,
        &router,
        "DescribeAddresses",
        &[param("AllocationId.1", &second_allocation)],
    )
    .await;
    assert!(
        element(&addresses, "associationId").is_none(),
        "case {case:?}: a refused association must leave the address unassociated, got \
         {addresses}"
    );

    // Naming the INTERFACE is what the refusal asked for, and it is served.
    let served = ok(
        case,
        &router,
        "AssociateAddress",
        &[
            param("AllocationId", &second_allocation),
            param("NetworkInterfaceId", &interface_id),
        ],
    )
    .await;
    assert!(
        element(&served, "associationId").is_some(),
        "case {case:?}: naming the interface must be served, got {served}"
    );
}

// ---------------------------------------------------------------------------
// RULE 4: one AMI-copy token names one request
// ---------------------------------------------------------------------------

/// RULE 4: a replayed `CopyImage` token answers the image the first call minted, and the same
/// token carrying ANY different parameter is refused `IdempotentParameterMismatch` and mints
/// nothing. The rows differ in which member of the replay differs.
#[tokio::test]
async fn one_copy_token_names_one_image_and_a_changed_request_is_a_mismatch() {
    /// `(case, the parameters the replay sends beside the token)`
    type Row = (&'static str, &'static [(&'static str, &'static str)]);
    let rows: [Row; 4] = [
        ("the same request again", &[("Name", "the-copy")]),
        ("a changed name", &[("Name", "another-copy")]),
        (
            "a changed description",
            &[("Name", "the-copy"), ("Description", "changed")],
        ),
        (
            "a changed encryption flag",
            &[("Name", "the-copy"), ("Encrypted", "true")],
        ),
    ];

    for (case, replay) in rows {
        let (router, engine) = emulator();
        let source = held_image(&engine, "the-source");

        let first = ok(
            case,
            &router,
            "CopyImage",
            &[
                param("ClientToken", "one-copy-token"),
                param("Name", "the-copy"),
                param("SourceImageId", &source),
                param("SourceRegion", REGION),
            ],
        )
        .await;
        let minted = element(&first, "imageId")
            .unwrap_or_else(|| panic!("case {case:?}: the copy must report its image: {first}"));

        let mut params = vec![
            param("ClientToken", "one-copy-token"),
            param("SourceImageId", &source),
            param("SourceRegion", REGION),
        ];
        params.extend(replay.iter().map(|(name, value)| param(name, value)));
        let (status, body) = api(&router, "CopyImage", &params).await;

        let unchanged = replay == rows[0].1;
        if unchanged {
            assert_eq!(
                status, 200,
                "case {case:?}: a replay of the same request must be served, got {status} with \
                 body {body}"
            );
            assert_eq!(
                element(&body, "imageId").as_deref(),
                Some(minted.as_str()),
                "case {case:?}: the replay must answer the image the first call minted, got \
                 {body}"
            );
        } else {
            assert_eq!(
                status, 400,
                "case {case:?}: a token spent on another request must be refused, got {status} \
                 with body {body}"
            );
            assert_eq!(
                error_code(&body),
                IDEMPOTENT_PARAMETER_MISMATCH,
                "case {case:?}: expected {IDEMPOTENT_PARAMETER_MISMATCH}, got body {body}"
            );
            assert_eq!(
                error_message(&body),
                "Wrong arguments for request with token one-copy-token",
                "case {case:?}: expected the mismatch sentence naming the token, got body {body}"
            );
        }

        // Either way the account holds exactly the ONE copy the first call made: the mismatch
        // minted nothing, and the replay answered the image that was already there.
        let copies = engine
            .state::<Ec2State>()
            .lock()
            .images
            .values()
            .filter(|image| {
                image
                    .name
                    .as_deref()
                    .is_some_and(|name| name == "the-copy" || name == "another-copy")
            })
            .count();
        assert_eq!(
            copies, 1,
            "case {case:?}: expected exactly one copy of the source, got {copies}"
        );
    }
}

// ---------------------------------------------------------------------------
// RULE 5: user data is base64 text
// ---------------------------------------------------------------------------

/// RULE 5: user data a launch TEMPLATE could not store — text the base64 codec cannot read —
/// is refused by both creates of one, and base64 text is served by each. "You must provide
/// base64-encoded text" (`RequestLaunchTemplateData$UserData`) is the member's own
/// requirement, and a template is kept for later launches, so text no launch from it could
/// decode is refused rather than stored. The rows span the forms text can take, and every one
/// of them is driven at BOTH creates, since the member is the same shape's.
#[tokio::test]
async fn user_data_that_is_not_base64_is_refused_by_both_launch_template_creates() {
    /// `(case, the text sent as user data, whether the API takes it)`
    type Row = (&'static str, &'static str, bool);
    let rows: [Row; 5] = [
        ("base64 text", BASE64_USER_DATA, true),
        ("no text at all", "", true),
        ("a plain shell program, never encoded", "#!/bin/sh", false),
        ("text outside the base64 alphabet", "not base64!", false),
        ("base64 text one character short of a group", "YWJjZA", false),
    ];

    for (case, user_data, served) in rows {
        let (router, engine) = emulator();
        let image_id = held_image(&engine, "the-user-data-image");

        // The template, and a second version of it: "you must provide base64-encoded text"
        // (`RequestLaunchTemplateData$UserData`).
        let (status, body) = api(
            &router,
            "CreateLaunchTemplate",
            &[
                param("LaunchTemplateName", "user-data-template"),
                param("LaunchTemplateData.ImageId", &image_id),
                param("LaunchTemplateData.UserData", user_data),
            ],
        )
        .await;
        assert_eq!(
            status,
            if served { 200 } else { 400 },
            "case {case:?}: CreateLaunchTemplate answered {status} with body {body}"
        );
        if !served {
            // A refused create stores no template, so the version below is driven from one
            // created with user data this API accepts.
            let body = ok(
                case,
                &router,
                "CreateLaunchTemplate",
                &[
                    param("LaunchTemplateName", "user-data-template"),
                    param("LaunchTemplateData.ImageId", &image_id),
                    param("LaunchTemplateData.UserData", BASE64_USER_DATA),
                ],
            )
            .await;
            assert!(
                element(&body, "launchTemplateId").is_some(),
                "case {case:?}: the fallback template must be created, got {body}"
            );
        }
        let (status, body) = api(
            &router,
            "CreateLaunchTemplateVersion",
            &[
                param("LaunchTemplateName", "user-data-template"),
                param("LaunchTemplateData.ImageId", &image_id),
                param("LaunchTemplateData.UserData", user_data),
            ],
        )
        .await;
        assert_eq!(
            status,
            if served { 200 } else { 400 },
            "case {case:?}: CreateLaunchTemplateVersion answered {status} with body {body}"
        );
    }
}

// ---------------------------------------------------------------------------
// RULE 6: a fleet names the version it launches from
// ---------------------------------------------------------------------------

/// RULE 6: a fleet's launch template specification must name a `Version` — "you must specify a
/// value, otherwise the request fails"
/// (`FleetLaunchTemplateSpecificationRequest$Version`) — so a configuration that leaves it out
/// is refused and places nothing, while each documented way of naming one is served. Both
/// surfaces that take such a specification are driven, since the rule is the shape's.
#[tokio::test]
async fn a_fleet_configuration_that_names_no_launch_template_version_is_refused() {
    for version in [None, Some("$Default"), Some("$Latest"), Some("1")] {
        let case = format!("a fleet naming the version {version:?}");
        let (router, engine) = emulator();
        let image_id = held_image(&engine, "the-fleet-image");
        let template = ok(
            &case,
            &router,
            "CreateLaunchTemplate",
            &[
                param("LaunchTemplateName", "fleet-version-template"),
                param("LaunchTemplateData.ImageId", &image_id),
                param("LaunchTemplateData.InstanceType", "t3.micro"),
            ],
        )
        .await;
        let template_id = element(&template, "launchTemplateId")
            .unwrap_or_else(|| panic!("case {case:?}: the template must be created: {template}"));

        let mut params = vec![
            param(
                "LaunchTemplateConfigs.1.LaunchTemplateSpecification.LaunchTemplateId",
                &template_id,
            ),
            param("Type", "instant"),
            param("TargetCapacitySpecification.TotalTargetCapacity", "1"),
            param(
                "TargetCapacitySpecification.DefaultTargetCapacityType",
                "on-demand",
            ),
        ];
        if let Some(version) = version {
            params.push(param(
                "LaunchTemplateConfigs.1.LaunchTemplateSpecification.Version",
                version,
            ));
        }
        let (status, body) = api(&router, "CreateFleet", &params).await;
        assert_eq!(
            status,
            if version.is_some() { 200 } else { 400 },
            "case {case:?}: CreateFleet answered {status} with body {body}"
        );
        if version.is_none() {
            assert_eq!(
                error_code(&body),
                MISSING_PARAMETER,
                "case {case:?}: expected {MISSING_PARAMETER}, got body {body}"
            );
            let fleets = engine.state::<Ec2State>().lock().fleets.len();
            assert_eq!(
                fleets, 0,
                "case {case:?}: a refused fleet request must store no fleet, got {fleets}"
            );
            let instances = engine.state::<Ec2State>().lock().instances.len();
            assert_eq!(
                instances, 0,
                "case {case:?}: a refused fleet request must launch nothing, got {instances}"
            );
        }

        // The Spot Fleet surface takes the same shape, and the same rule
        // (`FleetLaunchTemplateSpecification$Version`).
        let mut params = vec![
            param(
                "SpotFleetRequestConfig.IamFleetRole",
                "arn:aws:iam::000000000000:role/aws-ec2-spot-fleet-tagging-role",
            ),
            param("SpotFleetRequestConfig.TargetCapacity", "1"),
            param(
                "SpotFleetRequestConfig.LaunchTemplateConfigs.1.LaunchTemplateSpecification.\
                 LaunchTemplateId",
                &template_id,
            ),
        ];
        if let Some(version) = version {
            params.push(param(
                "SpotFleetRequestConfig.LaunchTemplateConfigs.1.LaunchTemplateSpecification.\
                 Version",
                version,
            ));
        }
        let (status, body) = api(&router, "RequestSpotFleet", &params).await;
        assert_eq!(
            status,
            if version.is_some() { 200 } else { 400 },
            "case {case:?}: RequestSpotFleet answered {status} with body {body}"
        );
    }
}

// ---------------------------------------------------------------------------
// RULE 7: an idempotency token is at most 64 ASCII characters
// ---------------------------------------------------------------------------

/// RULE 7: a `ClientToken` is accepted up to the length this API publishes for an idempotency
/// token and refused one character past it, whatever operation carries one. The rows are the
/// lengths around that bound, driven on an operation whose token the service RETAINS.
#[tokio::test]
async fn an_idempotency_token_past_the_published_length_is_refused() {
    let rows = [
        (1, true),
        (MAX_CLIENT_TOKEN_CHARS - 1, true),
        (MAX_CLIENT_TOKEN_CHARS, true),
        (MAX_CLIENT_TOKEN_CHARS + 1, false),
        (MAX_CLIENT_TOKEN_CHARS * 4, false),
    ];

    for (length, served) in rows {
        let case = format!("a {length}-character client token");
        let (router, engine) = emulator();
        let vpc = ok(&case, &router, "CreateVpc", &[param("CidrBlock", "10.7.0.0/16")]).await;
        let vpc_id = element(&vpc, "vpcId")
            .unwrap_or_else(|| panic!("case {case:?}: CreateVpc must report its VPC: {vpc}"));

        let (status, body) = api(
            &router,
            "CreateFlowLogs",
            &[
                param("ClientToken", &"t".repeat(length)),
                param("ResourceType", "VPC"),
                param("ResourceId.1", &vpc_id),
                param("TrafficType", "ALL"),
                param("LogDestinationType", "cloud-watch-logs"),
                param("LogGroupName", "the-suite-group"),
                param(
                    "DeliverLogsPermissionArn",
                    // The account this emulator answers for, which is the account a flow log's
                    // delivery role has to belong to.
                    "arn:aws:iam::000000000000:role/flow-logs-delivery",
                ),
            ],
        )
        .await;
        assert_eq!(
            status,
            if served { 200 } else { 400 },
            "case {case:?}: CreateFlowLogs answered {status} with body {body}"
        );
        let stored = engine.state::<Ec2State>().lock().flow_logs.len();
        assert_eq!(
            stored,
            usize::from(served),
            "case {case:?}: expected {} flow log(s) stored, got {stored}",
            usize::from(served)
        );
        if !served {
            assert_eq!(
                error_code(&body),
                INVALID_PARAMETER_VALUE,
                "case {case:?}: expected {INVALID_PARAMETER_VALUE}, got body {body}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// RULE 8: a Network Access Scope whose analyses still stand
// ---------------------------------------------------------------------------

/// RULE 8: deleting a Network Access Scope is refused while an analysis OF it still stands, and
/// served once the analyses are deleted — whatever number of them there are.
#[tokio::test]
async fn an_access_scope_is_not_deleted_while_its_analyses_stand() {
    for analyses in [1usize, 3] {
        let case = format!("a scope carrying {analyses} analysis(es)");
        let (router, engine) = emulator();
        let scope_id = engine
            .state::<Ec2State>()
            .lock()
            .insert_network_insights_access_scope(
                REGION,
                Vec::new(),
                AccessScopePaths::default(),
                None,
            )
            .unwrap_or_else(|| panic!("case {case:?}: the store holds room for the scope"));

        let mut analysis_ids = Vec::new();
        for index in 0..analyses {
            let body = ok(
                &case,
                &router,
                "StartNetworkInsightsAccessScopeAnalysis",
                &[
                    param("NetworkInsightsAccessScopeId", &scope_id),
                    param("ClientToken", &format!("analysis-{index}")),
                ],
            )
            .await;
            analysis_ids.push(
                element(&body, "networkInsightsAccessScopeAnalysisId").unwrap_or_else(|| {
                    panic!("case {case:?}: the start must report its analysis: {body}")
                }),
            );
        }

        // Every analysis but the last is deleted one at a time: the scope stays undeletable for
        // as long as ANY of them stands.
        for analysis_id in &analysis_ids {
            let (status, body) = api(
                &router,
                "DeleteNetworkInsightsAccessScope",
                &[param("NetworkInsightsAccessScopeId", &scope_id)],
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case:?}: the scope must not be deleted while {analysis_id} stands, got \
                 {status} with body {body}"
            );
            assert_eq!(
                error_code(&body),
                "NetworkInsightsAccessScopeInUseException",
                "case {case:?}: expected the scope's own in-use code, got body {body}"
            );
            assert!(
                engine
                    .state::<Ec2State>()
                    .lock()
                    .network_insights_access_scopes
                    .contains_key(&scope_id),
                "case {case:?}: a refused delete must leave the scope stored"
            );
            ok(
                &case,
                &router,
                "DeleteNetworkInsightsAccessScopeAnalysis",
                &[param("NetworkInsightsAccessScopeAnalysisId", analysis_id)],
            )
            .await;
        }

        // With the analyses gone the delete is served, and the scope stops being stored.
        let body = ok(
            &case,
            &router,
            "DeleteNetworkInsightsAccessScope",
            &[param("NetworkInsightsAccessScopeId", &scope_id)],
        )
        .await;
        assert_eq!(
            element(&body, "networkInsightsAccessScopeId").as_deref(),
            Some(scope_id.as_str()),
            "case {case:?}: the delete must answer the scope it removed, got {body}"
        );
        assert!(
            !engine
                .state::<Ec2State>()
                .lock()
                .network_insights_access_scopes
                .contains_key(&scope_id),
            "case {case:?}: the deleted scope must be gone from the store"
        );
    }
}
