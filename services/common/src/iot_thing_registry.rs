// SPDX-License-Identifier: CC0-1.0

//! Does the AWS IoT THING a caller-supplied `ThingArn` names exist? Put to the plane that
//! holds those records.
//!
//! Several services take an IoT thing as an input member and then do work that depends on
//! that record existing — a wireless device associated with a thing, a deployment targeting
//! one — and the record belongs to the AWS IoT control plane, not to any of them: nothing
//! outside that plane registers a thing, and a copy kept beside another service's store
//! would be a claim about a resource it does not own. So the question is ASKED of that
//! plane, over the emulator's in-process transport (`OperationContext::callback`), through
//! the reader the IoT model binds for a thing — `DescribeThing` (`GET /things/{thingName}`)
//! — and only its answer grounds a refusal.
//!
//! Two things are stated once here, and nothing else:
//!
//! * what a `ThingArn` NAMES ([`thing_name_of_arn`]) — the thing name of
//!   `arn:<partition>:iot:<region>:<account>:thing/<name>`, read through this crate's one ARN
//!   parse and held to the IoT family's own `ThingName` grammar
//!   ([`crate::iot_job_executions::is_modeled_thing_name`]), because a name outside it is one
//!   no `/things/{thingName}` request can address at all;
//! * what that plane ANSWERS about it ([`thing_record`], and [`thing_is_absent`] for a caller
//!   that only asks whether it is gone) — it HOLDS the record, carrying the identity it minted
//!   for that one creation of the name; it ANSWERED that it holds none (its modelled
//!   `ResourceNotFoundException`, HTTP 404); or it answered NOTHING. The last is every other
//!   case: a request that could not be built or signed, an answer that could not be read,
//!   another answer about the thing, and an assembly with no IoT mounted to ask (whose 404 is
//!   the front door's own `UnknownService`, told apart by the error shape the answer names).
//!   That asymmetry is the one [`crate::iam_role`] and [`crate::s3_uri`] take: a refusal is
//!   grounded in what the owning plane said, never in this process's silence.
//!
//! Each calling service keeps only the envelope its own API refuses with (the status, the
//! error shape and the wording); nothing about which things exist is decided per service.
//!
//! The per-service copy that predates this module has been RETIRED onto it:
//! `state::iot_target` in `service-com-amazonaws-greengrassv2-greengrassv2`, which asks the
//! same question of the same plane for a deployment's target (a thing GROUP beside a thing),
//! now reads that plane's answer through [`record_is_absent`] and keeps only its own reading
//! of a `targetArn`. Nothing NEW should restate the reading — call this module.
//!
//! Nothing here reads or writes any service's store or the clock: the only values that reach
//! the request are the thing name (held to the grammar above, whose every character stands
//! for itself in a URI path segment) and the Region (held to the ARN grammar's own label
//! form before it can land in an authority), plus the emulator's own credential, which the
//! shared signer ([`crate::in_process_sigv4`]) puts in the `Authorization` header and nowhere
//! else. The call goes back into this same emulator and reaches no network.

use ::aws_smithy_runtime_api::client::http::HttpConnector;
use ::aws_smithy_types::body::SdkBody;
use ::smithy_server_runtime::EmbeddedEmulator;

/// The vendor field an ARN of the AWS IoT control plane carries, and the signing name that
/// plane authenticates a request under (that model's `sigv4Name`/`endpointPrefix`).
pub const IOT: &str = "iot";

/// The resource type an ARN of ONE thing carries
/// (`arn:${Partition}:iot:${Region}:${Account}:thing/${ThingName}`).
pub const THING: &str = "thing";

/// The URI space the IoT model binds its thing reader under (`DescribeThing`:
/// `GET /things/{thingName}`).
const THINGS_SPACE: &str = "/things";

/// The status that plane answers for a name it holds no thing under: `DescribeThing` models
/// `ResourceNotFoundException` with `httpError` 404.
const NOT_FOUND_STATUS: u16 = 404;

/// The error SHAPE that refusal names, which is what separates it from any other 404 the
/// in-process hop may answer — the front door's own `UnknownService`, which is what an
/// assembly with no IoT mounted answers.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The media type a `restJson1` request and its answer carry.
const APPLICATION_JSON: &str = "application/json";

/// The THING NAME `thing_arn` names, or `None` when the value names no AWS IoT thing: it is
/// not a resource ARN of `iot`, its resource field is not `thing/<name>`, or the name is
/// outside the IoT family's own `ThingName` grammar
/// ([`crate::iot_job_executions::is_modeled_thing_name`], 1..128 characters of
/// `[a-zA-Z0-9:_-]`).
///
/// `None` means the question cannot be PUT: no `/things/{thingName}` request addresses such a
/// value, so this plane is never asked about it. What a service does with that is its own
/// rule, which is why nothing is decided here.
#[must_use]
pub fn thing_name_of_arn(thing_arn: &str) -> Option<&str> {
    let arn = crate::arn::parse_of(thing_arn, IOT)?;
    let (resource_type, name) = arn.resource.split_once('/')?;
    (resource_type == THING && crate::iot_job_executions::is_modeled_thing_name(name))
        .then_some(name)
}

/// The Region the thing `thing_arn` names is read in: the Region its OWN ARN carries, and
/// `request_region` when that field is not a Region label at all (a value carrying `/`, `@`,
/// `:`, `?` or `#` would re-point the authority the question is addressed to, so it names no
/// endpoint).
///
/// `None` when neither is a Region label, which is a question that cannot be addressed
/// anywhere; the caller's own default answers for it.
#[must_use]
pub fn registry_region<'value>(
    thing_arn: &'value str,
    request_region: &'value str,
) -> Option<&'value str> {
    crate::arn::region_of(thing_arn, IOT).or_else(|| crate::arn::region_label(request_region))
}

/// Whether the AWS IoT control plane ANSWERED that it holds no thing named `thing_name` in
/// `region`.
///
/// `true` is the one grounded refusal; `false` for every non-answer, as the module header
/// states. A name outside the grammar [`thing_name_of_arn`] holds one to is never asked
/// about, because no reader of that plane addresses it.
pub async fn thing_is_absent(callback: &EmbeddedEmulator, region: &str, thing_name: &str) -> bool {
    thing_record(callback, region, thing_name).await == ThingRecord::Absent
}

/// What the AWS IoT control plane ANSWERS about one thing: it holds that record, it answered
/// that it holds none, or it answered nothing at all.
///
/// The third case is a fact about this process rather than about the record — the question
/// could not be put, signed or read, or no such plane is mounted to ask — and grounds nothing,
/// which is the asymmetry the module header states.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThingRecord {
    /// That plane holds the thing, carrying the IDENTITY it minted for that record
    /// (`DescribeThing$thingId`) when its answer spells one. The identity belongs to one
    /// CREATION of the name: a thing deleted and created again under the same name is another
    /// record and carries another identity, which is how a caller that stored the identity can
    /// tell the two apart.
    Held { thing_id: Option<String> },
    /// That plane answered that it holds no such record (its modelled
    /// `ResourceNotFoundException`, HTTP 404).
    Absent,
    /// Nothing was answered.
    Unanswered,
}

/// What that plane answers about the thing named `thing_name` in `region`, read through the
/// reader the IoT model binds for one (`DescribeThing`, `GET /things/{thingName}`).
///
/// A name outside the IoT family's own `ThingName` grammar is never asked about, because no
/// reader of that plane addresses it, and neither is a `region` that is no Region label.
pub async fn thing_record(
    callback: &EmbeddedEmulator,
    region: &str,
    thing_name: &str,
) -> ThingRecord {
    if !crate::iot_job_executions::is_modeled_thing_name(thing_name) {
        return ThingRecord::Unanswered;
    }
    let Some(region) = crate::arn::region_label(region) else {
        return ThingRecord::Unanswered;
    };
    let Some(answer) = signed_get(callback, region, &format!("{THINGS_SPACE}/{thing_name}")).await
    else {
        return ThingRecord::Unanswered;
    };
    if answered_absent(&answer) {
        return ThingRecord::Absent;
    }
    if !answer.status().is_success() {
        // Another answer ABOUT the thing (a throttle, a fault, another plane's 404): it says
        // nothing about whether the record is there.
        return ThingRecord::Unanswered;
    }
    ThingRecord::Held {
        thing_id: described_thing_id(&answer),
    }
}

/// The identity that plane reports for the thing it just answered with
/// (`DescribeThing$thingId`), or `None` when its answer spells none.
fn described_thing_id(answer: &::aws_smithy_runtime_api::http::Response) -> Option<String> {
    Some(
        ::serde_json::from_slice::<::serde_json::Value>(answer.body().bytes()?)
            .ok()?
            .get(THING_ID_MEMBER)?
            .as_str()?
            .to_string(),
    )
}

/// The member that reader reports the thing's own identity under (`DescribeThing$thingId`,
/// "The ID of the thing to describe").
const THING_ID_MEMBER: &str = "thingId";

/// Whether the AWS IoT control plane ANSWERED, at `reader_path` in `region`, that it holds no
/// such record: its modelled `ResourceNotFoundException` (HTTP 404), and nothing else.
///
/// The question [`thing_is_absent`] is one of; public for a caller that addresses ANOTHER
/// reader of the same plane — a thing GROUP, say — so the asymmetry, the status and the error
/// shape that grounds a refusal are read in one place rather than per service. `reader_path`
/// is a path the IoT model BINDS (`/things/{thingName}`, `/thing-groups/{thingGroupName}`),
/// and every value in it is the caller's to hold to that member's own grammar before it lands
/// in a URI; `region` is held to the Region-label form here, because it lands in an authority.
pub async fn record_is_absent(
    callback: &EmbeddedEmulator,
    region: &str,
    reader_path: &str,
) -> bool {
    let Some(region) = crate::arn::region_label(region) else {
        return false;
    };
    let Some(answer) = signed_get(callback, region, reader_path).await else {
        return false;
    };
    answered_absent(&answer)
}

/// Whether one answer of that plane is its ANSWER that it holds no such record: the status its
/// readers refuse a missing record with and the error shape that refusal names, which is what
/// separates it from any other 404 the in-process hop may answer.
///
/// One predicate, so every reading of that plane's answer here tells an absence apart from a
/// non-answer the same way.
fn answered_absent(answer: &::aws_smithy_runtime_api::http::Response) -> bool {
    answer.status().as_u16() == NOT_FOUND_STATUS
        && named_error_shape(answer).as_deref() == Some(RESOURCE_NOT_FOUND)
}

/// `GET path` on the AWS IoT control plane in `region`, put in-process and answered as that
/// plane answered it.
///
/// `None` means the question could not be PUT: the request could not be built or signed, or
/// the transport did not answer — a fact about this process rather than about the record,
/// which is why a caller cannot read it as the addressed plane having said anything.
async fn signed_get(
    callback: &EmbeddedEmulator,
    region: &str,
    path: &str,
) -> Option<::aws_smithy_runtime_api::http::Response> {
    let host = format!("{IOT}.{region}.amazonaws.com");
    let mut request = ::http::Request::builder()
        .method("GET")
        .uri(format!("https://{host}{path}"))
        .header("host", &host)
        .header("accept", APPLICATION_JSON)
        .body(Vec::new())
        .ok()?;
    // The emulator verifies every request signature, so this call carries one too: the
    // credential the framework hands the calling service, signed through the tree's one
    // in-process signer, under the signing name the addressed plane authenticates.
    crate::in_process_sigv4::sign_callback_request(&mut request, IOT, region, callback)
        .await
        .ok()?;
    let (parts, body) = request.into_parts();
    let request = ::http::Request::from_parts(parts, SdkBody::from(::bytes::Bytes::from(body)));
    let request = ::aws_smithy_runtime_api::http::Request::try_from(request).ok()?;
    let connector = callback.http_connector();
    HttpConnector::call(&connector, request).await.ok()
}

/// The error SHAPE a rendered failure names, read from the two places a JSON failure carries
/// it — the header a REST client resolves the shape from, and the body's own discriminator —
/// through this crate's one reading of them
/// ([`crate::error_type_locator::answered_error_shape`]).
///
/// The header may carry the shape followed by `:<url>`, and either place may carry it
/// namespaced; neither the suffix nor the namespace is part of the shape's name, and no SDK
/// reads them as one.
fn named_error_shape(answer: &::aws_smithy_runtime_api::http::Response) -> Option<String> {
    crate::error_type_locator::answered_error_shape(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a `ThingArn` names ONE thing of the AWS IoT control plane — the `thing/<name>`
    /// resource of an `iot` ARN, whose name is in that family's own `ThingName` grammar — and
    /// names none otherwise.
    ///
    /// The rows differ along what the rule generalises over: the partition, the Region, the
    /// punctuation the grammar admits, the name at its published bound and one past it, a name
    /// outside its character set, another resource type of the same vendor, another vendor,
    /// and values that are no ARN at all.
    #[test]
    fn a_thing_arn_names_the_thing_it_spells() {
        // `ThingName`'s modelled bound (len 1..128), from the family's one reading of it.
        let longest = "a".repeat(crate::iot_job_executions::MAX_THING_NAME_LEN);
        let too_long = "a".repeat(crate::iot_job_executions::MAX_THING_NAME_LEN + 1);
        let cases: Vec<(String, Option<String>)> = vec![
            (
                "arn:aws:iot:us-east-1:000000000000:thing/sensor-1".to_string(),
                Some("sensor-1".to_string()),
            ),
            (
                "arn:aws-us-gov:iot:us-gov-west-1:000000000000:thing/Gov_Core-1:2".to_string(),
                Some("Gov_Core-1:2".to_string()),
            ),
            (
                format!("arn:aws:iot:eu-west-2:000000000000:thing/{longest}"),
                Some(longest.clone()),
            ),
            // Past the grammar's bound, and outside its character set: no reader of that
            // plane addresses such a name, so there is nothing to ask.
            (
                format!("arn:aws:iot:us-east-1:000000000000:thing/{too_long}"),
                None,
            ),
            (
                "arn:aws:iot:us-east-1:000000000000:thing/sp ace".to_string(),
                None,
            ),
            (
                "arn:aws:iot:us-east-1:000000000000:thing/nested/name".to_string(),
                None,
            ),
            ("arn:aws:iot:us-east-1:000000000000:thing/".to_string(), None),
            // Another resource of the same vendor, and another vendor altogether.
            (
                "arn:aws:iot:us-east-1:000000000000:thinggroup/Fleet".to_string(),
                None,
            ),
            (
                "arn:aws:iot:us-east-1:000000000000:certificate/abc".to_string(),
                None,
            ),
            (
                "arn:aws:iotwireless:us-east-1:000000000000:thing/sensor-1".to_string(),
                None,
            ),
            ("sensor-1".to_string(), None),
            (String::new(), None),
        ];
        for (thing_arn, expected) in cases {
            let named = thing_name_of_arn(&thing_arn).map(ToString::to_string);
            assert_eq!(
                named, expected,
                "case {thing_arn:?}: expected the thing {expected:?}, got {named:?}"
            );
        }
    }

    /// RULE: the thing is read in the Region its own ARN names, and in the Region of the
    /// request when that field is no Region label.
    ///
    /// The rows differ along which side carries a label: both, the ARN alone, the request
    /// alone, and neither — the last being a question no endpoint can be addressed with.
    #[test]
    fn the_registry_region_is_the_arns_own_where_it_names_one() {
        let cases: [(&str, &str, &str, Option<&str>); 5] = [
            (
                "the ARN's own Region",
                "arn:aws:iot:eu-west-2:000000000000:thing/sensor-1",
                "us-east-1",
                Some("eu-west-2"),
            ),
            (
                "a partition-global ARN, whose Region field is empty",
                "arn:aws:iot::000000000000:thing/sensor-1",
                "us-east-1",
                Some("us-east-1"),
            ),
            (
                "an ARN whose Region field would re-point an authority",
                "arn:aws:iot:evil.example.com/x:000000000000:thing/sensor-1",
                "us-west-2",
                Some("us-west-2"),
            ),
            (
                "a value that is no ARN of that vendor",
                "sensor-1",
                "ap-south-1",
                Some("ap-south-1"),
            ),
            (
                "neither side names a Region",
                "sensor-1",
                "Not A Region",
                None,
            ),
        ];
        for (case, thing_arn, request_region, expected) in cases {
            let resolved = registry_region(thing_arn, request_region);
            assert_eq!(
                resolved, expected,
                "case {case:?}: expected {expected:?}, got {resolved:?}"
            );
        }
    }
}
