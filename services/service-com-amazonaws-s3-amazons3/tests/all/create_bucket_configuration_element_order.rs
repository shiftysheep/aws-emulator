// SPDX-License-Identifier: CC0-1.0

//! What a `CreateBucketConfiguration` DOCUMENT says is decided by the elements it names, not by
//! the ORDER they arrive in nor by how many times one of them states the same value.
//!
//! The rules under test:
//!
//! * restXml writes a structure's members as child elements, and nothing in the published schema
//!   orders them, so a create's configuration says the same thing whichever order its containers
//!   and their members arrive in;
//! * a container that names a single member SEVERAL TIMES states that member once when every
//!   occurrence carries the same value — a codec binding a single member cannot tell one
//!   occurrence from two of them — and states two values for one member, which no reading of the
//!   published schema admits, when the occurrences DISAGREE;
//! * a directory create whose `Location` states a type the zone it names is not of, and one whose
//!   `Bucket` states a kind that create cannot make, are refused by NAMING the member at fault
//!   rather than by reporting the document's shape: `InvalidRequest` with the sentence S3 words
//!   for that member.
//!
//! Why it matters: a client whose SDK writes the configuration in another order, or writes one
//! element twice, is told its XML did not validate and re-sends the same document forever.

use super::bucket_lifecycle::{router, send_in_region, Answer};
use super::object_and_tagging_roundtrip::text;
use smithy_server_runtime::MultiServiceRouter;

/// The Region whose endpoint every create here is addressed to.
const REGION: &str = "us-west-2";
/// A zone of [`REGION`] that S3 Express One Zone is offered in — "an example AZ ID value is
/// `usw2-az1`" (`LocationInfo$Name`).
const ZONE: &str = "usw2-az1";

/// The code and the fixed sentence S3 answers a document that does not validate against the
/// schema this API publishes for it.
const MALFORMED_XML: &str = "MalformedXML";
/// See [`MALFORMED_XML`].
const MALFORMED_XML_MESSAGE: &str =
    "The XML you provided was not well-formed or did not validate against our published schema";

/// The code S3 answers a configuration whose MEMBER it refuses.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The `<Location>` container, with its two members in the order `reversed` asks for.
fn location(reversed: bool, location_type: &str) -> String {
    let members = [
        format!("<Type>{location_type}</Type>"),
        format!("<Name>{ZONE}</Name>"),
    ];
    let members = match reversed {
        true => format!("{}{}", members[1], members[0]),
        false => format!("{}{}", members[0], members[1]),
    };
    format!("<Location>{members}</Location>")
}

/// The `<Bucket>` container, with its two members in the order `reversed` asks for.
fn bucket_info(reversed: bool, bucket_type: &str) -> String {
    let members = [
        "<DataRedundancy>SingleAvailabilityZone</DataRedundancy>".to_string(),
        format!("<Type>{bucket_type}</Type>"),
    ];
    let members = match reversed {
        true => format!("{}{}", members[1], members[0]),
        false => format!("{}{}", members[0], members[1]),
    };
    format!("<Bucket>{members}</Bucket>")
}

/// `body` wrapped in the container a create's payload IS.
fn configuration(body: &str) -> String {
    format!(
        "<CreateBucketConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">{body}\
         </CreateBucketConfiguration>"
    )
}

/// `PUT /<bucket>` with `document` as the body, at [`REGION`]'s own endpoint.
async fn create(router: &MultiServiceRouter, name: &str, document: &str) -> Answer {
    send_in_region(router, REGION, "PUT", &format!("/{name}"), &[], document).await
}

/// `HEAD /<bucket>` at that same endpoint, which is how a create is read back.
async fn head(router: &MultiServiceRouter, name: &str) -> Answer {
    send_in_region(router, REGION, "HEAD", &format!("/{name}"), &[], "").await
}

/// RULE: the ORDER a configuration's containers and their members arrive in is no part of what
/// the document says, so every order places the bucket.
///
/// The rows span the order of the two containers against the order of each container's own two
/// members — eight documents stating one placement.
#[tokio::test]
async fn every_element_order_places_the_bucket() {
    let router = router();
    let mut index = 0usize;
    for containers_reversed in [false, true] {
        for location_reversed in [false, true] {
            for bucket_reversed in [false, true] {
                let location = location(location_reversed, "AvailabilityZone");
                let bucket = bucket_info(bucket_reversed, "Directory");
                let document = configuration(&match containers_reversed {
                    true => format!("{bucket}{location}"),
                    false => format!("{location}{bucket}"),
                });
                let case = format!(
                    "containers reversed: {containers_reversed}, location reversed: \
                     {location_reversed}, bucket reversed: {bucket_reversed}"
                );
                let name = format!("elemorder{index}--{ZONE}--x-s3");
                index += 1;
                let created = create(&router, &name, &document).await;
                assert_eq!(
                    created.status,
                    200,
                    "case {case:?}: expected 200, got {} with body {:?}",
                    created.status,
                    text(&created)
                );
                // The bucket really came into being: its own read reports the zone it was
                // placed in, which is what makes the create more than a reported success.
                let headed = head(&router, &name).await;
                assert_eq!(
                    (
                        headed.status,
                        headed.header("x-amz-bucket-location-name").as_deref()
                    ),
                    (200, Some(ZONE)),
                    "case {case:?}: the created bucket must report its zone, got {} and {:?}",
                    headed.status,
                    headed.header("x-amz-bucket-location-name")
                );
            }
        }
    }
}

/// RULE: a single member named SEVERAL times states that member once when the occurrences
/// agree, and states two values for one member — a document that does not validate — when they
/// disagree.
///
/// The rows differ along WHICH member is repeated (each member of each of the two containers,
/// and the Region the general purpose create names) and along whether the occurrences carry the
/// same value.
#[tokio::test]
async fn a_repeated_element_states_one_value_only_when_it_agrees() {
    let router = router();

    // (case, the configuration body, the name to ask for, whether the document validates)
    let rows: [(&str, String, String, bool); 8] = [
        (
            "the redundancy stated twice over, with one value",
            configuration(&format!(
                "{}<Bucket><DataRedundancy>SingleAvailabilityZone</DataRedundancy>\
                 <DataRedundancy>SingleAvailabilityZone</DataRedundancy>\
                 <Type>Directory</Type></Bucket>",
                location(false, "AvailabilityZone")
            )),
            format!("repeat-redundancy--{ZONE}--x-s3"),
            true,
        ),
        (
            "the redundancy stated twice over, with two values",
            configuration(&format!(
                "{}<Bucket><DataRedundancy>SingleAvailabilityZone</DataRedundancy>\
                 <DataRedundancy>SingleLocalZone</DataRedundancy>\
                 <Type>Directory</Type></Bucket>",
                location(false, "AvailabilityZone")
            )),
            format!("clash-redundancy--{ZONE}--x-s3"),
            false,
        ),
        (
            "the bucket type stated twice over, with one value",
            configuration(&format!(
                "{}<Bucket><DataRedundancy>SingleAvailabilityZone</DataRedundancy>\
                 <Type>Directory</Type><Type>Directory</Type></Bucket>",
                location(false, "AvailabilityZone")
            )),
            format!("repeat-type--{ZONE}--x-s3"),
            true,
        ),
        (
            "the zone stated twice over, with one value",
            configuration(&format!(
                "<Location><Type>AvailabilityZone</Type><Name>{ZONE}</Name>\
                 <Name>{ZONE}</Name></Location>{}",
                bucket_info(false, "Directory")
            )),
            format!("repeat-zone--{ZONE}--x-s3"),
            true,
        ),
        (
            "the zone stated twice over, with two values",
            configuration(&format!(
                "<Location><Type>AvailabilityZone</Type><Name>{ZONE}</Name>\
                 <Name>usw2-az3</Name></Location>{}",
                bucket_info(false, "Directory")
            )),
            format!("clash-zone--{ZONE}--x-s3"),
            false,
        ),
        (
            "the location type stated twice over, with one value",
            configuration(&format!(
                "<Location><Type>AvailabilityZone</Type><Type>AvailabilityZone</Type>\
                 <Name>{ZONE}</Name></Location>{}",
                bucket_info(false, "Directory")
            )),
            format!("repeat-loctype--{ZONE}--x-s3"),
            true,
        ),
        (
            "the Region stated twice over, with one value",
            configuration(&format!(
                "<LocationConstraint>{REGION}</LocationConstraint>\
                 <LocationConstraint>{REGION}</LocationConstraint>"
            )),
            "repeat-region-bucket".to_string(),
            true,
        ),
        (
            "the Region stated twice over, with two values",
            configuration(
                "<LocationConstraint>us-west-2</LocationConstraint>\
                 <LocationConstraint>us-east-2</LocationConstraint>",
            ),
            "clash-region-bucket".to_string(),
            false,
        ),
    ];

    for (case, document, name, validates) in rows {
        let created = create(&router, &name, &document).await;
        match validates {
            true => {
                assert_eq!(
                    created.status,
                    200,
                    "case {case:?}: the repeat states one value, so the create must be served, \
                     got {} with body {:?}",
                    created.status,
                    text(&created)
                );
                let headed = head(&router, &name).await;
                assert_eq!(
                    headed.status, 200,
                    "case {case:?}: the bucket must have come into being, got {}",
                    headed.status
                );
            }
            false => {
                assert_eq!(
                    (created.status, created.error_code().as_str()),
                    (400, MALFORMED_XML),
                    "case {case:?}: two values for one member do not validate, got {} {:?} with \
                     body {:?}",
                    created.status,
                    created.error_code(),
                    text(&created)
                );
                assert_eq!(
                    created.error_message(),
                    MALFORMED_XML_MESSAGE,
                    "case {case:?}: expected that code's fixed sentence, got {:?}",
                    created.error_message()
                );
                let headed = head(&router, &name).await;
                assert_eq!(
                    headed.status, 404,
                    "case {case:?}: a refused create must leave no bucket, got {}",
                    headed.status
                );
            }
        }
    }
}

/// RULE: a configuration member S3 cannot carry out is refused by NAMING that member — the
/// `Location` configuration's `Type` and the `Bucket` configuration's `Type` each carry their own
/// sentence, so a client reads which half of the document to change.
///
/// The rows differ along which member is at fault: a location type naming the other kind of zone
/// than the zone it names is, and a bucket type stated for a create that places its bucket in a
/// REGION rather than in a zone.
#[tokio::test]
async fn a_member_that_cannot_be_carried_out_is_named_in_the_refusal() {
    let router = router();

    // (case, the configuration body, the name to ask for, the sentence the refusal carries)
    let rows: [(&str, String, String, &str); 2] = [
        (
            "a Local Zone location type naming an Availability Zone",
            configuration(&format!(
                "{}{}",
                location(false, "LocalZone"),
                bucket_info(false, "Directory")
            )),
            format!("badloctype--{ZONE}--x-s3"),
            "Invalid Type value for Location configuration.",
        ),
        (
            "a bucket type stated beside the Region a general purpose create names",
            configuration(&format!(
                "<LocationConstraint>{REGION}</LocationConstraint>{}",
                bucket_info(false, "Directory")
            )),
            format!("badbuckettype--{ZONE}--x-s3"),
            "Invalid Bucket Type value for Bucket configuration.",
        ),
    ];

    for (case, document, name, sentence) in rows {
        let created = create(&router, &name, &document).await;
        assert_eq!(
            (
                created.status,
                created.error_code().as_str(),
                created.error_message().as_str()
            ),
            (400, INVALID_REQUEST, sentence),
            "case {case:?}: expected 400 {INVALID_REQUEST} {sentence:?}, got {} {:?} {:?}",
            created.status,
            created.error_code(),
            created.error_message()
        );
        let headed = head(&router, &name).await;
        assert_eq!(
            headed.status, 404,
            "case {case:?}: a refused create must leave no bucket, got {}",
            headed.status
        );
    }
}
