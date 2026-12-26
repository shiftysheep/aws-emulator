// SPDX-License-Identifier: CC0-1.0

//! Which ENDPOINT an ARN addresses a resource at, end to end over the wire.
//!
//! RULE: a Kinesis resource "is also scoped by Amazon Web Services Region"
//! (`CreateStreamInput$StreamName`) and an endpoint serves ONE Region, so an operation that
//! addresses a resource by ARN compares the Region segment of that ARN with the Region the
//! request was signed for BEFORE it looks the resource up: an ARN naming another Region addresses
//! nothing that endpoint could hold and is refused with the modelled `InvalidArgumentException`,
//! naming the ARN as it was sent. A caller that mis-targeted a Region is told its ARN and its
//! endpoint disagree rather than that the resource does not exist — which is the answer it would
//! otherwise retry, or recreate the resource against — so the two faults stay different error
//! classes: a well-formed ARN of THIS Region naming nothing is still the lookup miss.
//!
//! The recorded flow this was derived from calls `PutResourcePolicy` at one Region's endpoint
//! with a stream ARN of another, and is one row below. The rows differ along what the rule
//! generalises over: which operation carries the ARN, which member it arrives in (`ResourceARN`,
//! `StreamARN`, `ConsumerARN`), which resource KIND the ARN names, whether that resource exists
//! in the Region its ARN names, and which pair of Regions the two sides are.
//!
//! Every case drives the real awsJson1_1 request path, so the statuses, codes and messages
//! asserted here are the ones a client sees.

use serde_json::{json, Value};

use crate::channel_lifecycle::on_demand_stream_in;
use crate::resource_policies::policy_for;
use crate::stream_tags::{error_code, error_message, stream_arn, Emulator};

/// The modelled error an ARN of another Region is refused with.
const INVALID_ARGUMENT: &str = "InvalidArgumentException";

/// The error class a well-formed ARN of THIS Region naming nothing still earns, which is the
/// contrast every case is read against.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The sentence an ARN naming another Region is refused with: fixed text apart from the ARN,
/// copied from the request. Written out here rather than borrowed from the crate, so the wording
/// itself is what these cases pin.
fn says(arn: &str) -> String {
    format!("The region specified in the ARN '{arn}' does not match the endpoint region")
}

/// One call addressing a resource by ARN: the operation, and a body naming that ARN in the member
/// the operation takes it in.
fn calls(arn: &str, consumer_arn: &str) -> Vec<(&'static str, Value)> {
    vec![
        (
            "PutResourcePolicy",
            json!({ "ResourceARN": arn, "Policy": policy_for(arn, "Readers", "kinesis:GetRecords") }),
        ),
        ("GetResourcePolicy", json!({ "ResourceARN": arn })),
        ("DeleteResourcePolicy", json!({ "ResourceARN": arn })),
        ("ListTagsForResource", json!({ "ResourceARN": arn })),
        (
            "TagResource",
            json!({ "ResourceARN": arn, "Tags": { "owner": "team-a" } }),
        ),
        (
            "UntagResource",
            json!({ "ResourceARN": arn, "TagKeys": ["owner"] }),
        ),
        (
            "RegisterStreamConsumer",
            json!({ "StreamARN": arn, "ConsumerName": "region-targeting" }),
        ),
        ("DescribeStream", json!({ "StreamARN": arn })),
        ("DescribeStreamSummary", json!({ "StreamARN": arn })),
        ("ListShards", json!({ "StreamARN": arn })),
        ("ListStreamConsumers", json!({ "StreamARN": arn })),
        ("DeleteStream", json!({ "StreamARN": arn })),
        (
            "PutRecord",
            json!({ "StreamARN": arn, "Data": "eA==", "PartitionKey": "pk1" }),
        ),
        (
            "DescribeStreamConsumer",
            json!({ "ConsumerARN": consumer_arn }),
        ),
        (
            "DeregisterStreamConsumer",
            json!({ "ConsumerARN": consumer_arn }),
        ),
    ]
}

/// Every operation that addresses a resource by ARN refuses an ARN of another Region for that
/// Region, over every pair of Regions and whether or not the named resource exists where its ARN
/// says it does.
#[tokio::test]
async fn an_arn_of_another_region_is_refused_for_its_region() {
    let emulator = Emulator::new();

    // (case, the endpoint's Region, the Region the ARN names, whether a stream of that name was
    // created in the ARN's Region). The last row is the recorded pair.
    let rows: [(&str, &str, &str, bool); 4] = [
        ("a stream the other Region holds", "us-east-1", "eu-west-1", true),
        (
            "a stream nothing created in the Region its ARN names",
            "us-east-1",
            "eu-west-1",
            false,
        ),
        ("the two Regions the other way round", "eu-west-1", "us-east-1", true),
        ("another pair of Regions entirely", "ap-southeast-2", "us-west-2", true),
    ];

    for (case, endpoint_region, arn_region, created) in rows {
        let name = format!("region-targeting-{}", case.replace(' ', "-"));
        let arn = if created {
            on_demand_stream_in(&emulator, arn_region, &name).await
        } else {
            stream_arn(arn_region, &name)
        };
        let consumer_arn = format!("{arn}/consumer/region-targeting:1700000000");
        for (operation, body) in calls(&arn, &consumer_arn) {
            let label = format!("{case} through {operation}");
            let (status, response) = emulator.call_in(endpoint_region, operation, &body).await;
            assert_eq!(
                (status, error_code(&response).as_str()),
                (400, INVALID_ARGUMENT),
                "case {label}: expected the modelled refusal, got {status} with body {response}"
            );
            let expected = says(if body.get("ConsumerARN").is_some() {
                &consumer_arn
            } else {
                &arn
            });
            assert_eq!(
                error_message(&response),
                expected,
                "case {label}: expected the Region sentence, got {response}"
            );
        }
    }
}

/// The contrast: at the endpoint of the Region its ARN names, the very same ARN addresses the
/// resource — the call is served where the resource exists, and is the LOOKUP MISS, a different
/// error class, where nothing was created under it.
#[tokio::test]
async fn the_same_arn_addresses_its_resource_at_its_own_regions_endpoint() {
    let emulator = Emulator::new();
    let region = "eu-west-1";
    let held = on_demand_stream_in(&emulator, region, "region-targeting-held").await;
    let absent = stream_arn(region, "region-targeting-absent");

    // The read is served for the stream that Region holds.
    let (status, response) = emulator
        .call_in(region, "DescribeStreamSummary", &json!({ "StreamARN": held }))
        .await;
    assert_eq!(
        status, 200,
        "case the stream its own Region holds: expected the read to be served, got {status} with \
         body {response}"
    );

    // And an ARN of that same Region naming nothing is the lookup miss, never the Region
    // refusal: the two faults are different error classes.
    let (status, response) = emulator
        .call_in(
            region,
            "DescribeStreamSummary",
            &json!({ "StreamARN": absent }),
        )
        .await;
    assert_eq!(
        (status, error_code(&response).as_str()),
        (400, NOT_FOUND),
        "case a stream of this Region naming nothing: expected the lookup miss, got {status} with \
         body {response}"
    );
    assert_ne!(
        error_message(&response),
        says(&absent),
        "case a stream of this Region naming nothing: the Region sentence must not be stated for \
         an ARN of the endpoint's own Region, got {response}"
    );
}
