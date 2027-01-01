// SPDX-License-Identifier: CC0-1.0

//! WHERE the `DryRun` permission probe is answered relative to the VALUES a request states, for
//! the operations EC2 is recorded answering it in front of them — driven over the wire the
//! service speaks (`ec2Query`, through the crate's shared [`super::ec2_query`] harness).
//!
//! The rule under test: `DryRun` "checks whether you have the required permissions for the
//! action, WITHOUT ACTUALLY MAKING THE REQUEST, and provides an error response. If you have the
//! required permissions, the error response is DryRunOperation" (the member's own doc, carried by
//! every input shape that declares it). The request is not made, so on an operation whose probe
//! stands in front of the values it states NONE of them is read before the verdict: not a rule
//! the model declares, not the same rule where this service words EC2's own refusal of it, and
//! not a value the operation's own handler reads. What stays in FRONT of the verdict is what
//! leaves the request unreadable — text no member of its declared type can read.
//!
//! Its other half, which the rows below pin beside it: the value of a member the model declares
//! as an integer is read as the integer declared THERE at every depth of the parameter list, so a
//! value outside that width is refused under the parameter-value code EC2's clients branch on
//! with the one sentence EC2 words for the class, whether the request wrote it as a member of the
//! input itself or inside a structure nested under one — never under the transport code the
//! framework's reader gives a body it could not read.
//!
//! No row is the specification: each is one input along what the rule generalises over — which
//! side of dispatch refuses the value (the framework's constraint walk, the reader of the
//! parameter list, the operation's own handler), what kind of rule it breaks (a count, a published
//! length, a value set, an integer width), how deep in the input the member sits, and which
//! published bound of a width it falls on.

use std::sync::Arc;

use service_com_amazonaws_ec2_amazonec2::state::ComAmazonawsEc2Amazonec2State as Ec2State;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, elements, error_code, error_message, unescaped};
use super::wire::{param, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// EC2's answer to a probe a permitted caller makes, the status it carries it on, and the whole
/// sentence it carries — fixed text, naming nothing of the request.
const DRY_RUN_CODE: &str = "DryRunOperation";
const DRY_RUN_STATUS: u16 = 412;
const DRY_RUN_MESSAGE: &str = "Request would have succeeded, but DryRun flag is set.";

/// The status and the code every refusal of a VALUE below carries.
const REFUSAL_STATUS: u16 = 400;
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The operation whose criteria the first table probes.
const REPLACE_CRITERIA: &str = "ReplaceImageCriteriaInAllowedImagesSettings";

/// The operation whose policy document the same table probes.
const CREATE_FCA_POLICY: &str = "CreateNetworkingFlexCostAllocationPolicy";

/// The member a scan-result condition states the days since the last Amazon Inspector scan
/// under, whose `@range` publishes 0..2147483647
/// (`smithy_query(query="shape",shape="ScanResultCondition")`) — the member the width rows below
/// write at a NESTED position.
const SCAN_AGE: &str = "ImageCriterion.1.ScanResultCondition.MaxDaysSinceLastFindingScan";

/// The widest value that `@range` publishes, which is also the widest a 32-bit member can hold:
/// the bound the width rows sit on either side of.
const WIDEST_SCAN_AGE: &str = "2147483647";

/// The emulator the rows drive.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    super::ec2_query::emulator()
}

/// One `action` call carrying `params`.
async fn ec2_call(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// Assert that `params` under the flag is answered the probe's verdict, and that the same request
/// WITHOUT the flag is still refused `plain_code`.
async fn assert_the_probe_stands_in_front(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[Param],
    plain_code: &str,
) {
    let mut probe = params.to_vec();
    probe.push(param("DryRun", "true"));
    let (status, body) = ec2_call(router, action, &probe).await;
    assert_eq!(
        status, DRY_RUN_STATUS,
        "case {case:?}: expected HTTP {DRY_RUN_STATUS} from a probe of {action}, got {status} \
         with body {body}"
    );
    let answered = error_code(&body);
    assert_eq!(
        answered, DRY_RUN_CODE,
        "case {case:?}: expected {DRY_RUN_CODE} from a probe of {action}, got {answered:?} in \
         {body}"
    );
    let message = error_message(&body);
    assert_eq!(
        message, DRY_RUN_MESSAGE,
        "case {case:?}: expected the probe's own sentence, got {message:?}"
    );

    let (status, body) = ec2_call(router, action, params).await;
    let answered = error_code(&body);
    assert_eq!(
        (status, answered.as_str()),
        (REFUSAL_STATUS, plain_code),
        "case {case:?}: without the flag {action} must still be refused {plain_code}, got \
         {status} with body {body}"
    );
}

/// The fields one criterion naming `providers` contributes, at position 1 unless `position` says
/// otherwise — the ec2Query flattening of `ImageCriteria`, whose entries the wire keys as
/// `ImageCriterion.<n>` (`smithy_query(query="shape",shape="ImageCriterionRequestList")`).
fn criterion_providers(position: usize, providers: &[&str]) -> Vec<Param> {
    providers
        .iter()
        .enumerate()
        .map(|(index, provider)| {
            param(
                &format!("ImageCriterion.{position}.ImageProvider.{}", index + 1),
                provider,
            )
        })
        .collect()
}

/// A `natgw` policy whose document states `granularities` and one dimension that type publishes:
/// the reporting granularity is the member whose `@length` publishes exactly one entry
/// (`smithy_query(query="shape",shape="NatFlexCostAllocationPolicyDocument")`), and the DOCUMENT
/// is the record the call would store.
fn nat_policy(granularities: &[&str]) -> Vec<Param> {
    let mut params = vec![
        param("NetworkResourceType", "natgw"),
        param("NatFcaPolicyDocument.Dimensions.1", "data-transfer"),
    ];
    for (index, granularity) in granularities.iter().enumerate() {
        params.push(param(
            &format!("NatFcaPolicyDocument.ReportingGranularity.{}", index + 1),
            granularity,
        ));
    }
    params
}

/// RULE: on an operation whose probe stands in front of the values the request states, every one
/// of those values is answered BEHIND the verdict — whichever side of dispatch reads it — and the
/// same request without the flag is refused for the value exactly as it was.
#[tokio::test]
async fn a_probe_is_answered_before_every_value_the_request_states() {
    let (router, engine) = emulator();

    // The setting a probe must not disturb, stored through the operation's own writer.
    let held = criterion_providers(1, &["amazon"]);
    let (status, body) = ec2_call(&router, REPLACE_CRITERIA, &held).await;
    assert_eq!(
        status, 200,
        "the criteria a probe must not disturb must be stored, got {status} with body {body}"
    );

    // (the case, the operation, the members beside the flag, the code the same request without
    // the flag is refused with)
    let rows: Vec<(&str, &str, Vec<Param>, &str)> = vec![
        // Values the OPERATION'S OWN handler reads, each a different rule of the criteria it
        // stores: how many criteria, the words a provider takes, the combination `none` may be
        // given in, and the published length of a product code, of an image name and of a
        // watermark key — the last one a value inside a list entry inside a criterion.
        (
            "more criteria than the documented maximum",
            REPLACE_CRITERIA,
            (1..=11)
                .flat_map(|position| criterion_providers(position, &["amazon"]))
                .collect(),
            INVALID_PARAMETER_VALUE,
        ),
        (
            "a provider outside the words the member documents",
            REPLACE_CRITERIA,
            criterion_providers(1, &["nobody"]),
            INVALID_PARAMETER_VALUE,
        ),
        (
            "the exclusive provider word beside another",
            REPLACE_CRITERIA,
            criterion_providers(1, &["none", "amazon"]),
            "InvalidParameterCombination",
        ),
        (
            "a Marketplace product code past its documented length",
            REPLACE_CRITERIA,
            vec![param(
                "ImageCriterion.1.MarketplaceProductCode.1",
                "abcdefghijklmnopqrstuvwxyz0123",
            )],
            INVALID_PARAMETER_VALUE,
        ),
        (
            "an image name below its documented length",
            REPLACE_CRITERIA,
            vec![param("ImageCriterion.1.ImageName.1", "")],
            INVALID_PARAMETER_VALUE,
        ),
        (
            "a watermark key below its documented length",
            REPLACE_CRITERIA,
            vec![param("ImageCriterion.1.ImageWatermark.1.WatermarkKey", "")],
            INVALID_PARAMETER_VALUE,
        ),
        // A rule the MODEL declares over a member of the DOCUMENT the call would store, whose
        // refusal this service words in EC2's own sentence: both counts the member's `@length`
        // refuses.
        (
            "two entries under a document member that takes exactly one",
            CREATE_FCA_POLICY,
            nat_policy(&["vpc", "subnet"]),
            INVALID_PARAMETER_VALUE,
        ),
        (
            "four entries under the same member",
            CREATE_FCA_POLICY,
            nat_policy(&["vpc", "subnet", "account", "eni"]),
            INVALID_PARAMETER_VALUE,
        ),
        // A value outside the integer WIDTH the model declares, at both depths the request can
        // write one at and on both sides of the published bound.
        (
            "a nested value one past the widest the member's width holds",
            REPLACE_CRITERIA,
            vec![param(SCAN_AGE, "2147483648")],
            INVALID_PARAMETER_VALUE,
        ),
        (
            "a nested value one below the narrowest it holds",
            REPLACE_CRITERIA,
            vec![param(SCAN_AGE, "-2147483649")],
            INVALID_PARAMETER_VALUE,
        ),
        (
            "a value of the input's own member past that width",
            "AttachNetworkInterface",
            vec![
                param("NetworkInterfaceId", "eni-0123456789abcdef0"),
                param("InstanceId", "i-0123456789abcdef0"),
                param("DeviceIndex", "2147483648"),
            ],
            INVALID_PARAMETER_VALUE,
        ),
    ];

    for (case, action, params, plain_code) in &rows {
        assert_the_probe_stands_in_front(&router, case, action, params, plain_code).await;
    }

    // The CONTROL side of the width rows: the widest value the member's own range publishes is a
    // value it holds, so the request carrying it is SERVED rather than refused.
    let mut inside_the_width = criterion_providers(1, &["amazon"]);
    inside_the_width.push(param(SCAN_AGE, WIDEST_SCAN_AGE));
    let (status, body) = ec2_call(&router, REPLACE_CRITERIA, &inside_the_width).await;
    assert_eq!(
        status, 200,
        "case \"the widest value the width holds\": expected HTTP 200, got {status} with body \
         {body}"
    );

    // Every probe above performed nothing: the criteria read back are the ones the call under
    // the control row stored, and no policy was created.
    let (status, body) = ec2_call(&router, "GetAllowedImagesSettings", &[]).await;
    assert_eq!(
        status, 200,
        "the settings must still be readable, got {status} with body {body}"
    );
    let providers: Vec<String> = elements(&body, "imageProviderSet")
        .iter()
        .flat_map(|list| {
            elements(list, "item")
                .iter()
                .map(|item| unescaped(item))
                .collect::<Vec<String>>()
        })
        .collect();
    assert_eq!(
        providers,
        vec!["amazon".to_string()],
        "a probe stores no criteria: expected the one criterion the served calls stored, got \
         body {body}"
    );
    let policies = engine
        .state::<Ec2State>()
        .lock()
        .flex_cost_allocation_policies
        .len();
    assert_eq!(
        policies, 0,
        "a probe creates no policy: the store holds {policies}"
    );
}

/// RULE: the value of a member the model declares as an integer is read as the integer declared
/// THERE at every depth of the parameter list — a value the width cannot read is refused under
/// EC2's parameter-value code with the one sentence EC2 words for the class, naming the value the
/// request sent — and which fault the value has decides where the probe stands: a literal stating
/// a number outside the width its member publishes is a value of that parameter, so the verdict
/// stands in front of it, while text outside the literal form leaves the request unreadable and is
/// answered to a probe exactly as it is to the real call.
#[tokio::test]
async fn a_value_no_integer_member_can_read_is_refused_the_same_way_at_every_depth() {
    let (router, _engine) = emulator();

    // (the case, the member the value is written to, the value, whether a probe of the same
    // request is answered the verdict instead)
    let rows: [(&str, &str, &str, bool); 6] = [
        (
            "a nested value past the width",
            SCAN_AGE,
            "2147483648",
            true,
        ),
        (
            "a nested value of digits past every integer width",
            SCAN_AGE,
            "99999999999999999999",
            true,
        ),
        ("a nested value of letters", SCAN_AGE, "ten", false),
        ("nested value with a decimal point", SCAN_AGE, "1.5", false),
        (
            "a nested value of a deeper position still",
            "ImageCriterion.1.ImageWatermark.1.MaximumDaysSinceWatermarkCreated",
            "2147483648",
            true,
        ),
        (
            "a nested value of letters at that position",
            "ImageCriterion.1.ImageWatermark.1.MaximumDaysSinceWatermarkCreated",
            "ten",
            false,
        ),
    ];

    for (case, member, value, the_probe_stands_in_front) in rows {
        let params = vec![param(member, value)];
        let (status, body) = ec2_call(&router, REPLACE_CRITERIA, &params).await;
        assert_eq!(
            status, REFUSAL_STATUS,
            "case {case:?}: expected HTTP {REFUSAL_STATUS}, got {status} with body {body}"
        );
        let answered = error_code(&body);
        assert_eq!(
            answered, INVALID_PARAMETER_VALUE,
            "case {case:?}: expected {INVALID_PARAMETER_VALUE}, got {answered:?} in {body}"
        );
        let message = error_message(&body);
        let expected = format!("Invalid integer value {value}");
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );

        // The same request under the flag: the verdict stands in front of a value outside the
        // WIDTH the member declares, and behind text that is no integer at all.
        let mut probe = params.clone();
        probe.push(param("DryRun", "true"));
        let (status, body) = ec2_call(&router, REPLACE_CRITERIA, &probe).await;
        let answered = error_code(&body);
        let (due_status, due_code) = if the_probe_stands_in_front {
            (DRY_RUN_STATUS, DRY_RUN_CODE)
        } else {
            (REFUSAL_STATUS, INVALID_PARAMETER_VALUE)
        };
        assert_eq!(
            (status, answered.as_str()),
            (due_status, due_code),
            "case {case:?}: a probe must be answered {due_code} on HTTP {due_status}, got \
             {status} with body {body}"
        );
    }

    // The code EC2 answers these under is its own and not the framework reader's, whatever depth
    // the value sits at: nothing above may read as the transport failure of a body.
    let (_, body) = ec2_call(
        &router,
        REPLACE_CRITERIA,
        &[param(SCAN_AGE, "2147483648"), param("DryRun", "false")],
    )
    .await;
    assert_ne!(
        error_code(&body),
        "MalformedInput",
        "a value outside a declared width is a parameter EC2 refuses, not a body it could not \
         read: got {body}"
    );
}
