// SPDX-License-Identifier: CC0-1.0

//! The hop into Amazon EC2: the owner of every instance a key push names.
//!
//! An EC2 instance is EC2's resource, not this service's — this service models no operation
//! that launches, stops or terminates one — so whether an instance exists, which
//! Availability Zone it was launched in, what lifecycle state it is in, which instance
//! type it runs and which tags it carries is EC2's answer to give. Both pushes therefore ASK
//! EC2, over the AWS SDK
//! driven on the in-process callback
//! ([`smithy_server_runtime::OperationContext::callback`]), which routes inside this
//! emulator: no socket is opened, no name is resolved, nothing leaves the process, and this
//! crate names no other service's crate.
//!
//! What EC2 answers decides the push: an instance it reports is the instance the push is
//! served against, and an id it does not hold is `EC2InstanceNotFoundException`. Only when
//! EC2 cannot be asked AT ALL — an emulator with no EC2 mounted, where no service can
//! answer for an instance — is nothing known
//! ([`InstanceLookup::Unanswered`]), and the caller falls back to this service's own
//! registry ([`super::seed_instances`]) rather than inventing an answer here. Applying that
//! rule is [`InstanceLookup::resolve`], which is where both pushes resolve the instance a
//! key is pushed at.
//!
//! A FAILED hop is read by the same rule, from the error code EC2 answered it with
//! ([`refusal_code`]): a code exists only because a service answered the hop with an error
//! envelope, so a refusal carrying one is an ANSWER. A refusal of the ID is an answer about
//! the id — EC2 holds no such instance ([`InstanceLookup::Absent`]). A refusal of the CALL —
//! the rate it was made at, the caller making it, anything else EC2 would not serve — is an
//! answer that establishes nothing about the id ([`InstanceLookup::Refused`]), so this
//! service's own registry does not decide the push either: the push is refused with that
//! failure ([`super::push_refusal::hop_refused`]). Only a failure carrying NO code at all is
//! a hop nothing answered.
//!
//! A fact MISSING from an answer EC2 did give is not an answer that was never given: the
//! record EC2 reported is carried back with that one fact unestablished — which refuses
//! nothing — rather than discarded in favour of this service's own registry.

use std::collections::BTreeMap;

use super::{
    ComAmazonawsEc2instanceconnectAwsec2instanceconnectserviceState as ServiceStore, Instance,
    InstanceState,
};

/// What EC2 said about one instance id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstanceLookup {
    /// EC2 holds an instance with that id: this much of the record it reported.
    Owned(Instance),
    /// EC2 answered, and holds no instance with that id.
    Absent,
    /// EC2 answered, refusing the CALL rather than the id ([`HopRefusal`]), so its answer
    /// establishes nothing about which instances it holds.
    ///
    /// An answer all the same, so this service's own registry does not decide the push: the
    /// push is refused with the hop's own failure.
    Refused(HopRefusal),
    /// EC2 could not be asked at all, so nothing is known about the id.
    ///
    /// The ABSENCE of an answer, not an answer missing a fact: an instance EC2 reported
    /// without one of the members a push reads is [`Self::Owned`] with that member
    /// unestablished, because EC2 did answer for it. Nor is it an answer EC2 refused the
    /// call with, which is [`Self::Refused`].
    Unanswered,
}

/// How EC2 refused a hop it ANSWERED with a refusal of the call rather than of the resource
/// the call named.
///
/// An error code exists only because a service answered the hop with an error envelope
/// ([`refusal_code`]), so such a refusal is an answer — it is simply not an answer about the
/// instance: it establishes neither that EC2 holds one under that id nor that it holds none,
/// so nothing this service keeps of its own may stand in for it. Which answer each of these
/// becomes, and the sentence it carries, is stated for both pushes in
/// [`super::push_refusal::hop_refused`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HopRefusal {
    /// EC2 refused the RATE the call was made at.
    Throttled,
    /// EC2 refused the CALLER: credentials it could not validate, or a principal that is
    /// not authorized to ask it what the call asked.
    NotAuthorized,
    /// EC2 answered the call with something else no fact can be read through.
    Failed,
}

impl InstanceLookup {
    /// The record a push is served against, `None` for an id whose owner holds no instance,
    /// and the hop's own refusal for a call EC2 refused.
    ///
    /// This is the fallback rule, in one place for both pushes: EC2's answer decides — an
    /// instance it reported IS the instance the push is served against, an id it answered
    /// "absent" for is not found whatever this service's own registry holds, and a call it
    /// refused is answered with that refusal rather than from anything held here — and the
    /// fallback registry ([`super::seed_instances`]) is read ONLY when EC2 could not be
    /// asked at all. Both operations map the `None` to their own
    /// `EC2InstanceNotFoundException` and the `Err` through
    /// [`super::push_refusal::hop_refused`], so the rule lives here rather than once per
    /// handler, the way the state-to-outcome rule lives on
    /// [`InstanceState::blocks_connect`].
    ///
    /// `fallback` is this service's store ([`super::service_state`]); it is locked only on
    /// the branch that reads it, so the registry is never touched while EC2's answer stands.
    pub fn resolve(
        self,
        instance_id: &str,
        fallback: &::engine::ServiceState<ServiceStore>,
    ) -> Result<Option<Instance>, HopRefusal> {
        match self {
            Self::Owned(instance) => Ok(Some(instance)),
            Self::Absent => Ok(None),
            Self::Refused(refusal) => Err(refusal),
            Self::Unanswered => Ok(fallback.lock().instance(instance_id).cloned()),
        }
    }
}

/// The `InstanceTypeHypervisor` value EC2 reports for the instance types the serial console
/// supports: "Only Nitro instance types are currently supported"
/// (`EC2InstanceTypeInvalidException`), and whether a type runs on the Nitro System is a
/// fact of EC2's own instance-type catalog (`DescribeInstanceTypes`,
/// `InstanceTypeInfo$Hypervisor`) rather than a list kept here.
const NITRO_HYPERVISOR: &str = "nitro";

/// The EC2 client every hop here goes through.
///
/// `region` is the request's own signing region, so the hop stays in the Region the caller
/// addressed. The client is given the callback's own HTTP client, so the endpoint URL below
/// is only the address that transport routes on IN PROCESS. The credentials are the
/// callback's, which sign this in-process hop and never appear in a response.
fn client(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> ::aws_sdk_ec2::Client {
    let config = ::aws_sdk_ec2::Config::builder()
        .behavior_version(::aws_sdk_ec2::config::BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .region(::aws_sdk_ec2::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://ec2.{region}.amazonaws.com"))
        // The transport is in-process: there is nothing to retry, time out or watch for a
        // stalled stream, and each of those would need a sleep implementation this client is
        // not given. The same goes for caching the identity: the credentials the callback
        // hands over are used directly.
        .retry_config(::aws_sdk_ec2::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_ec2::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_ec2::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_ec2::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_ec2::Client::from_conf(config)
}

/// Ask EC2 about `instance_id` and answer what it said.
///
/// The record is built from the members EC2 reports for the instance — its state
/// (`Instance$State`), its Availability Zone (`Instance$Placement`), its instance type
/// (`Instance$InstanceType`) and its tags (`Instance$Tags`) — plus whether that type runs on
/// the Nitro System, which is a second question only EC2's instance-type catalog can answer
/// ([`instance_type_is_nitro`]) and which stays UNESTABLISHED where that catalog establishes
/// no answer.
///
/// EVERY member of that record is only as established as EC2's answer made it: a member EC2
/// did not report is carried back as unreported rather than as a value standing in for it, so
/// nothing this service answers later rests on a fact EC2 never stated — the lifecycle state
/// ([`reported_state`]), the zone ([`reported_zone`]), the instance type
/// ([`reported_instance_type`]) and the tag set ([`known_tags`]) are each carried as absent.
/// An absent member leaves the answer EC2 DID give standing: the instance it reported is
/// still the instance the push is served against, and nothing falls back to this service's
/// own registry for it.
pub async fn instance(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    instance_id: &str,
) -> InstanceLookup {
    let client = client(ctx, region);
    let answer = client
        .describe_instances()
        .instance_ids(instance_id)
        .send()
        .await;
    let described = match answer {
        Ok(output) => output,
        Err(error) => {
            // EC2 refusing the ID — an id it does not hold, or one it reads as malformed —
            // IS an answer: it holds no such instance. A refusal of the CALL is an answer
            // too, since only a service that answered the hop can have put an error code on
            // it, and it establishes nothing about the id; only a failure carrying no code
            // at all was never answered. That reading is one function for every hop into
            // EC2 ([`refused_lookup`]).
            let established = refused_lookup(refusal_code(&error).as_deref());
            ::tracing::debug!(
                %region,
                %instance_id,
                ?established,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "a hop asking Amazon EC2 about the instance a key push named came back with \
                 a failure"
            );
            return established;
        }
    };

    let Some(reported) = described
        .reservations()
        .iter()
        .flat_map(|reservation| reservation.instances())
        .find(|reported| reported.instance_id() == Some(instance_id))
    else {
        return InstanceLookup::Absent;
    };

    // Whether the type EC2 reported supports the serial console is EC2's instance-type
    // catalog's to establish, and an answer it does not establish is carried back AS
    // unestablished: a catalog answer with no hypervisor on it (a bare metal type runs none at
    // all) states nothing about the Nitro System, so it is not read as the fact that the type
    // is not Nitro — the same rule the lifecycle state, the zone and the account-level grant
    // ([`serial_console_access_enabled`]) are held to.
    let serial_console_supported =
        instance_type_is_nitro(ctx, region, reported_instance_type(reported).as_deref()).await;

    InstanceLookup::Owned(reported_instance(
        instance_id,
        reported,
        serial_console_supported,
    ))
}

/// The record EC2's answer establishes for one instance it reported, with every member only
/// as established as that answer made it.
///
/// `serial_console_supported` is the second question, asked of EC2's instance-type catalog
/// ([`instance_type_is_nitro`]) rather than read off this answer, and is passed in as whatever
/// that catalog established.
fn reported_instance(
    instance_id: &str,
    reported: &::aws_sdk_ec2::types::Instance,
    serial_console_supported: Option<bool>,
) -> Instance {
    Instance {
        instance_id: instance_id.to_string(),
        availability_zone: reported_zone(reported),
        instance_type: reported_instance_type(reported),
        state: reported_state(reported),
        serial_console_supported,
        // The instance's tags are EC2's too (`Instance$Tags`), and a key push is authorized
        // over them, so the set EC2 reported is carried back — as a set that is KNOWN only
        // where EC2 reported it in full ([`known_tags`]).
        tags: known_tags(reported.tags()),
    }
}

/// The lifecycle state EC2 reported an instance in (`Instance$State`, `InstanceState$Name`),
/// and `None` where its answer named no state this service knows.
///
/// Both `Instance$State` and `InstanceState$Name` are optional members of EC2's own answer, and
/// a refusal taken on the state states, as a fact, which state the instance was found in — so
/// an answer carrying neither, or naming a value this service cannot read, establishes no
/// state rather than standing in for one. That leaves the rest of EC2's answer standing: the
/// instance it reported IS the instance the push is served against, with its state
/// unestablished and therefore refusing nothing ([`Instance::connect_blocked`]), exactly as an
/// unreported zone ([`reported_zone`]) and an unestablished serial-console capability refuse
/// nothing. It is NOT [`InstanceLookup::Unanswered`], which is the absence of an answer
/// altogether and is the one case this service's own registry decides.
fn reported_state(reported: &::aws_sdk_ec2::types::Instance) -> Option<InstanceState> {
    reported
        .state()
        .and_then(|state| state.name())
        .and_then(|name| InstanceState::from_ec2_name(name.as_str()))
}

/// The instance type EC2 reported for an instance (`Instance$InstanceType`), and `None` where
/// it reported none.
///
/// A type it did not report is carried back as unreported rather than as a type-shaped value:
/// `InstanceType` names a type, so the empty string is not one of them.
fn reported_instance_type(reported: &::aws_sdk_ec2::types::Instance) -> Option<String> {
    reported
        .instance_type()
        .map(|instance_type| instance_type.as_str().to_string())
        .filter(|instance_type| !instance_type.is_empty())
}

/// The Availability Zone EC2 reported an instance was launched in (`Instance$Placement`,
/// `Placement$AvailabilityZone`), and `None` where it reported none.
///
/// A push may name the zone its instance was launched in, and refusing one states, as a fact,
/// which zone that is — a fact only EC2 can establish. An answer carrying no `Placement`, or
/// a placement carrying no zone, establishes none, so it is carried back UNESTABLISHED rather
/// than as the empty string: the same rule the lifecycle state ([`reported_state`]) and the
/// tag set below are read by, and the empty string could not be the zone of anything anyway,
/// since the modelled
/// `AvailabilityZone` member is 6..32 characters long. A value EC2 reported stands as
/// reported; an empty one names no zone, so it establishes none either.
fn reported_zone(reported: &::aws_sdk_ec2::types::Instance) -> Option<String> {
    reported
        .placement()
        .and_then(|placement| placement.availability_zone())
        .filter(|zone| !zone.is_empty())
        .map(str::to_string)
}

/// The tag set EC2 reported for an instance, where it reported it IN FULL, and `None` where it
/// did not.
///
/// A key push is authorized over the tags of the instance it names, and publishing the tag
/// condition keys for a set states, as a fact, that every key absent from it is a tag the
/// instance does not carry ([`super::authorization::Conditions::new`]) — which only a set read
/// in full supports. A tag EC2 reports without a key or without a value is not a
/// `(key, value)` pair an authorization clause can be decided against, and inventing an empty
/// string for the missing half would state a pair EC2 did not report, so a reported set
/// carrying one is not known: none of it is published, rather than a set with that tag
/// dropped being passed off as the complete one.
fn known_tags(reported: &[::aws_sdk_ec2::types::Tag]) -> Option<BTreeMap<String, String>> {
    reported
        .iter()
        .map(|tag| Some((tag.key()?.to_string(), tag.value()?.to_string())))
        .collect()
}

/// Whether `instance_type` runs on the AWS Nitro System, as EC2's instance-type catalog
/// reports it (`InstanceTypeInfo$Hypervisor`); `None` when EC2 did not answer, so the
/// capability is not established — a type nothing reported at all included.
///
/// A catalog row carrying NO hypervisor is one of those unanswered cases rather than a
/// negative one: `InstanceTypeInfo$Hypervisor` names the hypervisor a type runs on, so a type
/// that runs none — a bare metal type, whose guest sits on the hardware — has no value to
/// report there, and its silence says nothing about the Nitro System either way.
pub async fn instance_type_is_nitro(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    instance_type: Option<&str>,
) -> Option<bool> {
    let instance_type = instance_type.filter(|instance_type| !instance_type.is_empty())?;
    let described = client(ctx, region)
        .describe_instance_types()
        .instance_types(::aws_sdk_ec2::types::InstanceType::from(instance_type))
        .send()
        .await
        .ok()?;
    let hypervisor = described
        .instance_types()
        .iter()
        .find(|info| {
            info.instance_type()
                .is_some_and(|name| name.as_str() == instance_type)
        })
        .and_then(|info| info.hypervisor())?;
    Some(hypervisor.as_str() == NITRO_HYPERVISOR)
}

/// Whether the account may use the EC2 serial console, as EC2 reports it
/// (`GetSerialConsoleAccessStatus`, the status EC2's own `EnableSerialConsoleAccess` and
/// `DisableSerialConsoleAccess` move); `Ok(None)` when NOTHING answered the hop, so the
/// caller falls back to the toggle this service keeps.
///
/// A hop EC2 refused is `Err`, by the same reading as the instance hop above: EC2 answered,
/// so the toggle this service keeps does not stand in for its answer, and the push is refused
/// with the hop's own failure ([`super::push_refusal::hop_refused`]).
pub async fn serial_console_access_enabled(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> Result<Option<bool>, HopRefusal> {
    match client(ctx, region)
        .get_serial_console_access_status()
        .send()
        .await
    {
        Ok(answered) => Ok(answered.serial_console_access_enabled()),
        Err(error) => {
            let established = answered_refusal(refusal_code(&error).as_deref());
            ::tracing::debug!(
                %region,
                ?established,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "a hop asking Amazon EC2 for the account's serial-console access came back \
                 with a failure"
            );
            match established {
                Some(refusal) => Err(refusal),
                None => Ok(None),
            }
        }
    }
}

/// The EC2 error codes in which EC2 answers that it holds NO instance under the id a request
/// named: an id that is not one of its instances, and one it cannot read as an instance id at
/// all (the two `InvalidInstanceID.*` codes the EC2 API Reference lists among its client error
/// codes). Either is an answer ABOUT THE ID.
const INSTANCE_ABSENT_CODES: &[&str] = &[
    "InvalidInstanceID.NotFound",
    "InvalidInstanceID.Malformed",
];

/// The error codes in which EC2 refuses the RATE a call was made at: the code the EC2 API
/// Reference lists for a request rate above the permitted one, beside the codes every AWS
/// service shares for a throttled request.
const THROTTLED_CODES: &[&str] = &[
    "RequestLimitExceeded",
    "Throttling",
    "ThrottlingException",
    "RequestThrottled",
];

/// The error codes in which EC2 refuses the CALLER rather than the call's values: the two the
/// EC2 API Reference lists for credentials it could not validate and for a principal that may
/// not perform the operation, beside the codes every AWS service shares for a credential or a
/// signature it refuses.
///
/// A code NEITHER catalog names is [`HopRefusal::Failed`] rather than an unasked hop, which is
/// why the 501 `NotImplemented` of an operation this emulator has not written yet refuses the
/// push instead of letting this service's own registry answer for an EC2 that did answer: a
/// discarded answer is the one thing the records kept here must never stand in for.
const NOT_AUTHORIZED_CODES: &[&str] = &[
    "AuthFailure",
    "UnauthorizedOperation",
    "AccessDenied",
    "AccessDeniedException",
    "InvalidClientTokenId",
    "MissingAuthenticationToken",
    "SignatureDoesNotMatch",
];

/// What a FAILED hop asking EC2 about one instance id established, from the code EC2 answered
/// the refusal with.
///
/// The one reading of a refused instance hop: a code among [`INSTANCE_ABSENT_CODES`] is EC2
/// answering about the id, every other code is EC2 answering a refusal of the CALL
/// ([`answered_refusal`]) — which decides nothing about the id and is not this service's
/// registry's to answer either — and no code at all is a hop nothing answered.
fn refused_lookup(code: Option<&str>) -> InstanceLookup {
    if code.is_some_and(|code| INSTANCE_ABSENT_CODES.contains(&code)) {
        return InstanceLookup::Absent;
    }
    match answered_refusal(code) {
        Some(refusal) => InstanceLookup::Refused(refusal),
        None => InstanceLookup::Unanswered,
    }
}

/// How EC2 refused a hop, from the error code it answered the refusal with; `None` for a
/// failure carrying no code at all, which no service answered.
///
/// A code is by this crate's own reading of it "the error code EC2 answered a refusal with"
/// ([`refusal_code`]), so a refusal carrying one reached a service and came back from it: it
/// is never read as a hop that could not be made. An unrecognised code is an answer all the
/// same — [`HopRefusal::Failed`], a call EC2 would not serve — because reading it as "nothing
/// answered" is exactly what would let this service's own records decide a call EC2 took.
///
/// Taking the CODE rather than the error keeps this classification one body for every hop and
/// every SDK error type that reaches it, which the workspace's single integration-test binary
/// links unoptimised, and leaves it a function of nothing but EC2's answer.
fn answered_refusal(code: Option<&str>) -> Option<HopRefusal> {
    let code = code?;
    if THROTTLED_CODES.contains(&code) {
        return Some(HopRefusal::Throttled);
    }
    if NOT_AUTHORIZED_CODES.contains(&code) {
        return Some(HopRefusal::NotAuthorized);
    }
    Some(HopRefusal::Failed)
}

/// The error code EC2 answered a refusal with, when the failure carries one at all.
fn refusal_code<E, R>(error: &::aws_sdk_ec2::error::SdkError<E, R>) -> Option<String>
where
    E: ::aws_sdk_ec2::error::ProvideErrorMetadata + ::std::error::Error + 'static,
    R: ::std::fmt::Debug,
{
    use ::aws_sdk_ec2::error::ProvideErrorMetadata;
    error.code().map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Region every hop below is made in, and the one its requests are addressed to.
    const REGION: &str = "us-east-1";

    /// This service's own identity, as the framework hands it to a handler — the shape id and
    /// the signing name the router routes this service's requests on.
    const IDENTITY: ::smithy_server_runtime::ServiceIdentity =
        ::smithy_server_runtime::ServiceIdentity::new(
            "com.amazonaws.ec2instanceconnect#AWSEC2InstanceConnectService",
            "ec2-instance-connect",
        );

    /// The request parts a hop is made from; nothing here is read by the hop itself, which
    /// takes its Region as an argument.
    fn request_parts() -> ::http::request::Parts {
        ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("ec2-instance-connect.{REGION}.amazonaws.com"))
            .body(())
            .expect("build the request")
            .into_parts()
            .0
    }

    /// RULE, over a REAL hop: an emulator that mounts no Amazon EC2 answers the hop with
    /// nothing that carries an EC2 error code, so nothing answered it — and that, and only
    /// that, is where this service's own registry decides the push.
    #[tokio::test]
    async fn a_hop_no_ec2_answers_is_unanswered_and_the_registry_decides() {
        let engine = ::std::sync::Arc::new(::engine::InMemoryEngine::new());
        let mut router = ::smithy_server_runtime::MultiServiceRouter::new();
        router.set_request_authentication(false);
        // Only this service: there is no EC2 in this emulator to ask about an instance.
        router.register_service(crate::EmulatedService::new(::std::sync::Arc::clone(&engine)));
        let parts = request_parts();
        let ctx = ::smithy_server_runtime::OperationContext::new(
            &parts,
            &IDENTITY,
            ::smithy_server_runtime::EmbeddedEmulator::from_router(router),
        );
        let store = super::super::service_state(&*engine).expect("the service state");
        let seeded = super::super::seed_instances();
        let seeded = seeded.first().expect("the fallback registry seeds entries");
        {
            let mut guard = store.lock();
            for instance in super::super::seed_instances() {
                guard.register_instance(instance);
            }
        }

        let lookup = instance(&ctx, REGION, &seeded.instance_id).await;
        assert_eq!(
            lookup,
            InstanceLookup::Unanswered,
            "a hop into an emulator that mounts no EC2 must be unanswered, got {lookup:?}"
        );
        let resolved = lookup.resolve(&seeded.instance_id, &store);
        assert_eq!(
            resolved,
            Ok(Some(seeded.clone())),
            "an unanswered hop must leave this service's own registry to decide, got \
             {resolved:?}"
        );

        // The account's serial-console grant is read over the same transport, by the same
        // rule: nothing answered it, so the toggle this service keeps decides.
        let access = serial_console_access_enabled(&ctx, REGION).await;
        assert_eq!(
            access,
            Ok(None),
            "a hop into an emulator that mounts no EC2 must establish no account grant, got \
             {access:?}"
        );
    }

    /// How EC2 reported an instance's placement: no `Placement` at all, a placement carrying
    /// no `AvailabilityZone`, or one carrying `Some(zone)`.
    fn described(placement: Option<Option<&str>>) -> ::aws_sdk_ec2::types::Instance {
        let mut builder = ::aws_sdk_ec2::types::Instance::builder();
        if let Some(zone) = placement {
            let mut placement = ::aws_sdk_ec2::types::Placement::builder();
            if let Some(zone) = zone {
                placement = placement.availability_zone(zone);
            }
            builder = builder.placement(placement.build());
        }
        builder.build()
    }

    /// How EC2 reported an instance's lifecycle state: no `Instance$State` at all, a state
    /// carrying no `InstanceState$Name`, or one carrying a name.
    fn described_state(state: Option<Option<&str>>) -> ::aws_sdk_ec2::types::Instance {
        let mut builder = ::aws_sdk_ec2::types::Instance::builder().instance_type(
            ::aws_sdk_ec2::types::InstanceType::from(REPORTED_INSTANCE_TYPE),
        );
        if let Some(name) = state {
            let mut reported = ::aws_sdk_ec2::types::InstanceState::builder();
            if let Some(name) = name {
                reported = reported.name(::aws_sdk_ec2::types::InstanceStateName::from(name));
            }
            builder = builder.state(reported.build());
        }
        builder.build()
    }

    /// The instance type every reported record below carries, so a case can tell EC2's answer
    /// apart from the seeded fallback entry for the same id (which is another type).
    const REPORTED_INSTANCE_TYPE: &str = "m5.large";

    /// One row of the lifecycle table: what the case is called, the state EC2 reported (the
    /// outer `Option` is `Instance$State`, the inner one its `Name`), and the state that is
    /// then established.
    type StateRow = (
        &'static str,
        Option<Option<&'static str>>,
        Option<InstanceState>,
    );

    /// The lifecycle state of an instance is the one EC2 named in `Instance$State`, and is
    /// UNESTABLISHED where EC2 reported no state, a state with no name, or a name this service
    /// does not know — and an unestablished state leaves the rest of EC2's answer standing:
    /// the record is still the one EC2 reported, and its state refuses nothing.
    #[test]
    fn a_lifecycle_state_is_established_only_where_ec2_named_one_this_service_knows() {
        let rows: Vec<StateRow> = vec![
            ("no state reported at all", None, None),
            ("a state carrying no name", Some(None), None),
            ("a state carrying an empty name", Some(Some("")), None),
            (
                "a name no instance-state-name value spells",
                Some(Some("hibernating")),
                None,
            ),
            ("pending", Some(Some("pending")), Some(InstanceState::Pending)),
            ("running", Some(Some("running")), Some(InstanceState::Running)),
            (
                "stopping",
                Some(Some("stopping")),
                Some(InstanceState::Stopping),
            ),
            ("stopped", Some(Some("stopped")), Some(InstanceState::Stopped)),
            (
                "shutting-down",
                Some(Some("shutting-down")),
                Some(InstanceState::ShuttingDown),
            ),
            (
                "terminated",
                Some(Some("terminated")),
                Some(InstanceState::Terminated),
            ),
        ];

        // The id of an entry the fallback registry seeds, so a case that read the registry
        // instead of EC2's answer would answer with another instance type.
        let seeded = super::super::seed_instances();
        let seeded = seeded.first().expect("the fallback registry seeds entries");
        let store = ::engine::InMemoryEngine::new().state::<ServiceStore>();

        for (case, reported, expected) in rows {
            let described = described_state(reported);
            let state = reported_state(&described);
            assert_eq!(
                state, expected,
                "case {case:?}: expected the state {expected:?}, got {state:?}"
            );

            let record = reported_instance(&seeded.instance_id, &described, Some(true));
            assert_eq!(
                record.state, expected,
                "case {case:?}: expected the reported record to carry {expected:?}, got {:?}",
                record.state
            );

            // EC2 answered for the instance, so its answer is what the push is served
            // against — the fallback registry is not read for it, whatever it holds for the
            // same id.
            let resolved =
                InstanceLookup::Owned(record.clone()).resolve(&record.instance_id, &store);
            assert_eq!(
                resolved.as_ref().ok().and_then(Option::as_ref),
                Some(&record),
                "case {case:?}: expected EC2's own record to be served, got {resolved:?}"
            );
            assert_eq!(
                resolved
                    .as_ref()
                    .ok()
                    .and_then(Option::as_ref)
                    .and_then(|instance| instance.instance_type.as_deref()),
                Some(REPORTED_INSTANCE_TYPE),
                "case {case:?}: expected the instance type EC2 reported, got {resolved:?}"
            );

            // And nothing about that state refuses the push unless EC2 named a state that
            // cannot take a key.
            let blocked = record.connect_blocked();
            let expected_block =
                expected.and_then(|state| state.blocks_connect().map(|blocked| (blocked, state)));
            assert_eq!(
                blocked, expected_block,
                "case {case:?}: expected the push to be refused by {expected_block:?}, got \
                 {blocked:?}"
            );
        }
    }

    /// One row of the resolution table: what the case is called, what EC2 said about the id,
    /// the id the push named, and the record the push is then served against (`Err` for a hop
    /// EC2 refused, which no record of this service answers).
    type ResolveRow<'a> = (
        &'static str,
        InstanceLookup,
        &'a str,
        Result<Option<Instance>, HopRefusal>,
    );

    /// The fallback registry decides a push ONLY where NOTHING answered the hop into EC2: an
    /// instance EC2 reported is served against EC2's record, an id EC2 answered "absent" for
    /// is not found whatever the registry holds, and a call EC2 REFUSED is answered with that
    /// refusal — the registry standing in for none of them.
    #[test]
    fn the_fallback_registry_is_read_only_where_ec2_could_not_be_asked() {
        let seeded = super::super::seed_instances();
        let seeded = seeded.first().expect("the fallback registry seeds entries");
        let store = ::engine::InMemoryEngine::new().state::<ServiceStore>();
        // A well-formed id (`^i-[a-f0-9]+$`) the registry seeds no entry for.
        let unseeded = "i-0fedcba9876543210";

        let owned = reported_instance(&seeded.instance_id, &described_state(None), Some(true));
        let elsewhere = Instance {
            instance_id: unseeded.to_string(),
            ..owned.clone()
        };
        let rows: Vec<ResolveRow<'_>> = vec![
            (
                "EC2 reported the instance, in no state it named",
                InstanceLookup::Owned(owned.clone()),
                &seeded.instance_id,
                Ok(Some(owned.clone())),
            ),
            (
                "EC2 reported an id the registry does not hold",
                InstanceLookup::Owned(elsewhere.clone()),
                unseeded,
                Ok(Some(elsewhere)),
            ),
            (
                "EC2 answered that it holds no such instance",
                InstanceLookup::Absent,
                &seeded.instance_id,
                Ok(None),
            ),
            (
                "EC2 could not be asked, and the registry holds the id",
                InstanceLookup::Unanswered,
                &seeded.instance_id,
                Ok(Some(seeded.clone())),
            ),
            (
                "EC2 could not be asked, and the registry does not hold the id",
                InstanceLookup::Unanswered,
                unseeded,
                Ok(None),
            ),
            (
                "EC2 refused the rate the call was made at, for an id the registry holds",
                InstanceLookup::Refused(HopRefusal::Throttled),
                &seeded.instance_id,
                Err(HopRefusal::Throttled),
            ),
            (
                "EC2 refused the caller, for an id the registry holds",
                InstanceLookup::Refused(HopRefusal::NotAuthorized),
                &seeded.instance_id,
                Err(HopRefusal::NotAuthorized),
            ),
            (
                "EC2 refused the call some other way, for an id the registry holds",
                InstanceLookup::Refused(HopRefusal::Failed),
                &seeded.instance_id,
                Err(HopRefusal::Failed),
            ),
            (
                "EC2 refused the call, for an id the registry does not hold",
                InstanceLookup::Refused(HopRefusal::Failed),
                unseeded,
                Err(HopRefusal::Failed),
            ),
        ];

        for (case, lookup, instance_id, expected) in rows {
            let resolved = lookup.resolve(instance_id, &store);
            assert_eq!(
                resolved, expected,
                "case {case:?}: expected {expected:?}, got {resolved:?}"
            );
        }
    }

    /// One row of the refusal table: what the case is called, the error code EC2 answered the
    /// hop with (`None` for a failure carrying none at all), and what that establishes about
    /// the instance id the hop named.
    type RefusalRow = (&'static str, Option<&'static str>, InstanceLookup);

    /// What a hop EC2 refused establishes is read from the error CODE EC2 answered it with: a
    /// code exists only because a service answered the hop, so EVERY code is an answer — the
    /// `InvalidInstanceID.*` codes an answer about the id, every other code an answer refusing
    /// the call, which decides nothing about the id — and only a failure carrying NO code at
    /// all is a hop nothing answered.
    ///
    /// The rows span what the rule generalises over: both codes EC2 answers about an id, a
    /// throttled call, a call refused for its caller, codes nothing here anticipated, and a
    /// failure with no code.
    #[test]
    fn a_refused_hop_is_read_from_the_code_ec2_answered_it_with() {
        let rows: Vec<RefusalRow> = vec![
            (
                "an id EC2 holds no instance under",
                Some("InvalidInstanceID.NotFound"),
                InstanceLookup::Absent,
            ),
            (
                "an id EC2 cannot read as an instance id",
                Some("InvalidInstanceID.Malformed"),
                InstanceLookup::Absent,
            ),
            (
                "a request rate above the permitted one",
                Some("RequestLimitExceeded"),
                InstanceLookup::Refused(HopRefusal::Throttled),
            ),
            (
                "the throttling code every AWS service shares",
                Some("ThrottlingException"),
                InstanceLookup::Refused(HopRefusal::Throttled),
            ),
            (
                "credentials EC2 could not validate",
                Some("AuthFailure"),
                InstanceLookup::Refused(HopRefusal::NotAuthorized),
            ),
            (
                "a principal not authorized to perform the operation",
                Some("UnauthorizedOperation"),
                InstanceLookup::Refused(HopRefusal::NotAuthorized),
            ),
            (
                "a signature EC2 refused",
                Some("SignatureDoesNotMatch"),
                InstanceLookup::Refused(HopRefusal::NotAuthorized),
            ),
            (
                "a dry-run probe EC2 answered",
                Some("DryRunOperation"),
                InstanceLookup::Refused(HopRefusal::Failed),
            ),
            (
                "an operation no EC2 of this emulator serves yet",
                Some("NotImplemented"),
                InstanceLookup::Refused(HopRefusal::Failed),
            ),
            (
                "a parameter value EC2 refused",
                Some("InvalidParameterValue"),
                InstanceLookup::Refused(HopRefusal::Failed),
            ),
            (
                "a fault of EC2 itself",
                Some("InternalError"),
                InstanceLookup::Refused(HopRefusal::Failed),
            ),
            (
                "a failure carrying no code at all",
                None,
                InstanceLookup::Unanswered,
            ),
        ];

        for (case, code, expected) in rows {
            let read = refused_lookup(code);
            assert_eq!(
                read, expected,
                "case {case:?} (code {code:?}): expected {expected:?}, got {read:?}"
            );
        }
    }

    /// One row of the placement table: what the case is called, the placement EC2 reported
    /// (the outer `Option` is the placement, the inner one its zone), and the zone that is
    /// then established.
    type PlacementRow = (
        &'static str,
        Option<Option<&'static str>>,
        Option<&'static str>,
    );

    /// The zone of an instance is the one EC2 reported in its placement, and is UNESTABLISHED
    /// where EC2 reported no placement, a placement with no zone, or a zone that names none —
    /// never the empty string, which the modelled `AvailabilityZone` (6..32 characters) could
    /// not be.
    #[test]
    fn a_zone_is_established_only_where_ec2_reported_one() {
        let rows: Vec<PlacementRow> = vec![
            ("no placement reported at all", None, None),
            ("a placement carrying no zone", Some(None), None),
            ("a placement carrying an empty zone", Some(Some("")), None),
            (
                "a placement carrying a zone",
                Some(Some("us-east-1a")),
                Some("us-east-1a"),
            ),
            (
                "a placement carrying a zone of another region",
                Some(Some("eu-west-1b")),
                Some("eu-west-1b"),
            ),
            (
                "a placement carrying a three-segment region's zone",
                Some(Some("ap-northeast-1d")),
                Some("ap-northeast-1d"),
            ),
        ];

        for (case, placement, expected) in rows {
            let expected = expected.map(str::to_string);
            let zone = reported_zone(&described(placement));
            assert_eq!(
                zone, expected,
                "case {case:?}: expected {expected:?}, got {zone:?}"
            );
        }
    }

    /// One `Instance$Tags` entry as EC2 reports it, with either half left out when it is
    /// `None`.
    fn tag(key: Option<&str>, value: Option<&str>) -> ::aws_sdk_ec2::types::Tag {
        let mut builder = ::aws_sdk_ec2::types::Tag::builder();
        if let Some(key) = key {
            builder = builder.key(key);
        }
        if let Some(value) = value {
            builder = builder.value(value);
        }
        builder.build()
    }

    /// One row: what the case is called, the tags EC2 reported, and the set that is then
    /// known in full (`None` for a set that is not known).
    type Row = (
        &'static str,
        Vec<::aws_sdk_ec2::types::Tag>,
        Option<Vec<(&'static str, &'static str)>>,
    );

    /// A tag set EC2 reported in full is known, the empty set included — EC2 answered for the
    /// instance, so an empty list is the fact that it carries no tags — while a set carrying a
    /// tag either half of which EC2 did not report is not known at all, whatever else it
    /// carries.
    #[test]
    fn a_tag_set_is_known_only_where_every_tag_ec2_reported_is_a_pair() {
        let pair = ("Environment", "staging");
        let rows: Vec<Row> = vec![
            ("no tag reported at all", vec![], Some(vec![])),
            (
                "one whole pair",
                vec![tag(Some(pair.0), Some(pair.1))],
                Some(vec![pair]),
            ),
            (
                "two whole pairs",
                vec![
                    tag(Some(pair.0), Some(pair.1)),
                    tag(Some("Team"), Some("platform")),
                ],
                Some(vec![("Team", "platform"), pair]),
            ),
            (
                "a value EC2 reported as empty, which is a value",
                vec![tag(Some(pair.0), Some(""))],
                Some(vec![(pair.0, "")]),
            ),
            ("a tag with no value", vec![tag(Some(pair.0), None)], None),
            ("a tag with no key", vec![tag(None, Some(pair.1))], None),
            (
                "one whole pair beside a tag with no value",
                vec![tag(Some(pair.0), Some(pair.1)), tag(Some("Team"), None)],
                None,
            ),
        ];
        for (case, reported, expected) in rows {
            let expected = expected.map(|pairs| {
                pairs
                    .into_iter()
                    .map(|(key, value)| (key.to_string(), value.to_string()))
                    .collect::<BTreeMap<String, String>>()
            });
            let known = known_tags(&reported);
            assert_eq!(
                known, expected,
                "case {case:?}: expected {expected:?}, got {known:?}"
            );
        }
    }
}
