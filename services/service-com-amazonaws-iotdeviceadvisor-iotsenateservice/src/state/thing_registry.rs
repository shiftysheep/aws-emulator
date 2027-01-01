// SPDX-License-Identifier: CC0-1.0

//! The THING a suite run's primary device is named by, resolved against the plane that owns
//! thing records.
//!
//! `SuiteRunConfiguration$primaryDevice` is the device a run drives, named by "a thing ARN or
//! a certificate ARN"
//! (`smithy_query(query="shape",shape="SuiteRunConfiguration",model_path="services/service-com-amazonaws-iotdeviceadvisor-iotsenateservice/smithy-model/com-amazonaws-iotdeviceadvisor-iotsenateservice.json")`).
//! A thing is a record of the AWS IoT control plane rather than of this service — nothing here
//! registers one — so a `thingArn` is not a string a start keeps on trust: it names the device
//! the run would connect, and a value naming a thing that plane holds no record for names no
//! device the run could ever drive. Such a start is refused with the operation's modelled
//! client-input error before any run is minted, so the definition's run list is unchanged and
//! a caller learns its device reference is wrong where it sent it, rather than reading a
//! missing device out of a timed-out test result.
//!
//! The question is ASKED of the plane that holds the answer, over the emulator's in-process
//! transport, through this workspace's one reading of a `ThingArn` and of that plane's answer
//! about it ([`::service_common::iot_thing_registry`]); nothing is decided here and no copy of
//! which things exist is kept beside this service's store. The same asymmetry the shared
//! module states holds: only an ANSWER that the record is not there refuses a start, so an
//! assembly with no IoT control plane to ask refuses nothing.
//!
//! This service keeps only the ENVELOPE its own API refuses with — the error shape, which the
//! handler picks, and the sentence ([`absent_thing_message`]).

/// The text Device Advisor refuses a suite run whose primary device names a thing that does
/// not exist with.
///
/// Fixed text whose one variable part is the ARN the request named the device by, taken from
/// `suiteRunConfiguration.primaryDevice.thingArn` — the value the caller has to repair — and
/// stated as every refusal of this crate states a request-supplied value
/// ([`super::echoed_value`], [`super::bounded_message`]), so a value longer than a message may
/// carry cannot push the sentence past the bound `Message` publishes.
///
/// RECORDED: a start whose primary device names no thing is answered `ValidationException`
/// with exactly this sentence.
pub fn absent_thing_message(thing_arn: &str) -> String {
    super::bounded_message(format!(
        "Thing does not exist for {}",
        super::echoed_value(thing_arn)
    ))
}

/// The refusal a run configuration whose primary device names a thing that plane holds no
/// record for earns, or `None` when the run has a thing to drive.
///
/// The one grounded refusal is that plane ANSWERING that it holds no such record
/// ([`::service_common::iot_thing_registry::thing_is_absent`]). Everything else establishes
/// nothing and accepts the start, which is the asymmetry the shared module states: a value
/// that SPELLS no thing of that plane
/// ([`::service_common::iot_thing_registry::thing_name_of_arn`]) addresses no reader of it, so
/// there is no answer to refuse by, and neither has an assembly with no such plane mounted
/// said anything. What a `thingArn` has to BE is checked where every other rule of the shape
/// is ([`super::run_configuration_violation`]).
///
/// A configuration naming its device by a certificate alone resolves no thing, so there is
/// nothing to ask: the shape's own requirement (one of the two ARNs) is checked there too.
///
/// Call it with NO store guard held — it awaits.
pub async fn absent_primary_device_violation(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    configuration: &crate::ops::types::SuiteRunConfiguration,
) -> Option<String> {
    let thing_arn = configuration.primary_device.thing_arn.as_deref()?;
    let thing_name = ::service_common::iot_thing_registry::thing_name_of_arn(thing_arn)?;
    // The record lives in the Region its own ARN names; a value whose Region field names no
    // endpoint falls back to the Region the request was signed for, and this service's default
    // answers for a request that names none.
    let registry_region = ::service_common::iot_thing_registry::registry_region(thing_arn, region)
        .unwrap_or(super::DEFAULT_REGION);
    ::service_common::iot_thing_registry::thing_is_absent(
        ctx.callback(),
        registry_region,
        thing_name,
    )
    .await
    .then(|| absent_thing_message(thing_arn))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the sentence is the service's own fixed text followed by the ARN the request
    /// named the device by, and it fits the member it travels in whatever the caller sent.
    ///
    /// The rows differ along what the rule generalises over: the partition, the Region, the
    /// thing name, and a value as long as the member carrying it admits.
    #[test]
    fn the_refusal_states_the_arn_the_device_was_named_by() {
        let longest = format!(
            "arn:aws:iot:us-east-1:000000000000:thing/{}",
            "t".repeat(2048 - "arn:aws:iot:us-east-1:000000000000:thing/".len())
        );
        let cases = [
            "arn:aws:iot:us-east-1:000000000000:thing/sensor-1",
            "arn:aws-us-gov:iot:us-gov-west-1:000000000000:thing/Gov_Core-1:2",
            "arn:aws:iot:eu-west-2:000000000000:thing/device-under-test",
            longest.as_str(),
        ];
        for thing_arn in cases {
            let message = absent_thing_message(thing_arn);
            assert!(
                message.starts_with("Thing does not exist for arn:"),
                "case {thing_arn:?}: the sentence must be the service's own, got {message:?}"
            );
            assert!(
                message.chars().count() <= super::super::MAX_MESSAGE_LENGTH,
                "case {thing_arn:?}: a refusal must fit the member it travels in, got {} \
                 characters",
                message.chars().count()
            );
            if thing_arn.chars().count() <= 256 {
                assert_eq!(
                    message,
                    format!("Thing does not exist for {thing_arn}"),
                    "case {thing_arn:?}: the ARN must be stated as the request sent it"
                );
            }
        }
    }
}
