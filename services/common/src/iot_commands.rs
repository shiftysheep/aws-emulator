// SPDX-License-Identifier: CC0-1.0

//! Which IoT COMMANDS exist, and the few facts about one that a reader outside the
//! control plane needs: the index `StartCommandExecution` resolves a `commandArn`
//! against.
//!
//! A command is a CONTROL-PLANE resource — `iot:CreateCommand` creates one,
//! `iot:UpdateCommand` deprecates one, `iot:DeleteCommand` removes it — while the
//! operation that starts an execution of one, `iot-jobs-data:StartCommandExecution`,
//! is served by the IoT Jobs DATA plane, a different crate. Starting an execution is
//! only possible for a command that exists, and only in the form that command admits,
//! so the two services have to consult ONE store rather than each keeping a copy of
//! the answer. This module is that store, and it lives in the shared crate because
//! the engine keys state BY TYPE: a type two service crates share must be declared in
//! a crate they both depend on.
//!
//! It holds an ARN — a command's identity on the wire (`CommandArn`,
//! `arn:<partition>:iot:<region>:<account>:command/<commandId>`) — and the facts a
//! reader outside the control plane DECIDES on ([`CommandFacts`]): whether the
//! command's payload is static, and whether it has been deprecated. It also holds the
//! PAYLOAD a command hands its device ([`CommandPayload`]), because the call that
//! delivers it — `StartCommandExecution`, which publishes the execution's request on the
//! device's reserved MQTT topic — is outside the control plane too, and the VALUE each
//! parameter the command declares assumes when a start assigns it none
//! ([`IotCommandRegistry::parameter_defaults`]), because the call that MATERIALISES those
//! values into an execution is that same one. The rest of the command's own record —
//! its parameters' types, conditions and descriptions, its description and its tags —
//! stays with its owner, so this is an index and not a second copy of the resource.
//!
//! WHO WRITES IT: the owner. `iot:CreateCommand` registers the ARN it mints here with
//! the facts the create decided and the values its declared parameters assume,
//! `iot:UpdateCommand` records a deprecation it makes,
//! and `iot:DeleteCommand` removes the entry. A `commandArn` this index does not hold
//! names a command that does not exist — which is exactly what
//! `StartCommandExecution` must then refuse. The IoT control plane already carries the
//! same shape of store for the same reason: its `thing_types` / `billing_groups` sets
//! exist so `CreateThing` can refuse a name that is not in them, and stay empty until
//! `CreateThingType` / `CreateBillingGroup` are implemented.
//!
//! Only the TYPE lives here. Each service reaches it through its own
//! `state::command_registry`, beside the accessor for its own store, so this
//! crate needs no dependency on the engine.

use std::collections::BTreeMap;

/// How many commands the index holds at once.
///
/// The set grows only through the control plane's create, so it is
/// client-influenced and has to be bounded; the bound is the IoT Device
/// Management default quota's order of magnitude rather than a published number,
/// and a create past it is refused with [`RegisterRefusal::QuotaExceeded`]
/// instead of growing the store without limit.
pub const MAX_REGISTERED_COMMANDS: usize = 10_000;

/// What a reader outside the control plane has to know about a command to tell
/// whether a request naming it can be served at all.
///
/// Both flags are decided by the control plane and read by the data plane, which is
/// why they live in the shared index rather than being guessed from the ARN (which
/// says nothing about either) or duplicated as a second store.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CommandFacts {
    /// Whether the command's payload is STATIC: it was created with a literal
    /// `payload` and no `payloadTemplate`, so no per-execution parameter can be
    /// substituted into it. `CreateCommand` decides this once, and a command's
    /// payload is not something `UpdateCommand` can change.
    pub static_payload: bool,
    /// Whether the command has been deprecated (`iot:UpdateCommand$deprecated`): it
    /// still exists and is still readable, but it is no longer a command new
    /// executions may be created from.
    pub deprecated: bool,
}

/// The PAYLOAD a command hands its device: the bytes a command execution of it is
/// delivered with, and the content type that says how the device is to read them.
///
/// It lives in the shared index rather than in the owning control plane's own record
/// because the call that DELIVERS it to the device is in another crate
/// (`iot-jobs-data`: `StartCommandExecution`), and the bytes a device is handed must be
/// the bytes the create supplied — not a second copy that could drift from it.
///
/// Only a command created with a literal `payload` (`CreateCommand$payload`, "the payload
/// object for the static command") has one; a command whose payload is generated from a
/// `payloadTemplate` has none here, because nothing has generated those bytes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandPayload {
    /// `CommandPayload$content`: "the static payload file for the command", verbatim.
    pub content: Vec<u8>,
    /// `CommandPayload$contentType`: "the content type that specifies the format type of
    /// the payload file", e.g. `application/json`. `None` for a payload created without
    /// one, which says nothing about how the bytes are to be read.
    pub content_type: Option<String>,
}

/// The VALUE of one command parameter: the modelled `CommandParameterValue`, which
/// "can only have one of the below fields listed" — one member per parameter type.
///
/// It lives in the shared index for the same reason [`CommandPayload`] does: the
/// values a command DECLARES for its parameters are written by the control plane
/// (`iot:CreateCommand`) and read by the plane that starts an execution
/// (`iot-jobs-data:StartCommandExecution`), which is another crate, and both planes
/// carry one parameter value in one form — the JSON a command execution's document
/// holds it as ([`CommandParameterValue::to_json`]) — so the two cannot disagree
/// about how a value is spelled.
///
/// Each member is the model's own: `S` a string, `B` a boolean, `I` a 32-bit integer,
/// `L` a long, `D` a double, `BIN` a blob and `UL` an unsigned long, which the model
/// carries as a DECIMAL STRING (`UnsignedLongParameterValue`, `length 1..20`,
/// `pattern ^[0-9]*$`) rather than as a number.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CommandParameterValue {
    /// `S`, "an attribute of type String".
    pub s: Option<String>,
    /// `B`, "an attribute of type Boolean".
    pub b: Option<bool>,
    /// `I`, "an attribute of type Integer (Thirty-Two Bits)".
    pub i: Option<i32>,
    /// `L`, "an attribute of type Long".
    pub l: Option<i64>,
    /// `D`, "an attribute of type Double (Sixty-Four Bits)".
    pub d: Option<f64>,
    /// `BIN`, "an attribute of type Binary" — the bytes themselves, which the wire
    /// carries base64.
    pub bin: Option<Vec<u8>>,
    /// `UL`, "an attribute of type unsigned long", as the decimal string its shape
    /// declares.
    pub ul: Option<String>,
}

impl CommandParameterValue {
    /// Whether this value sets a member at all: a structure with none set assigns the
    /// parameter nothing, and is not a value an execution can carry
    /// ("the `commandParameterValue` can only have one of the below fields listed").
    #[must_use]
    pub fn is_set(&self) -> bool {
        self.s.is_some()
            || self.b.is_some()
            || self.i.is_some()
            || self.l.is_some()
            || self.d.is_some()
            || self.bin.is_some()
            || self.ul.is_some()
    }

    /// This value as JSON, keyed by the member the model names on the wire (`S`, `B`,
    /// `I`, `L`, `D`, `BIN`, `UL`) — the form a command execution's job document
    /// carries each of its parameters in, and the form the control plane reads back
    /// out of that document to report the execution's `parameters`.
    ///
    /// A blob is base64, the restJson1 form. An unsigned long stays a decimal STRING, as
    /// its shape declares: rendering it as a number would hand a client a differently
    /// typed member than the model declares, and lose precision past 2^53. The digits are
    /// the VALUE's own ([`canonical_unsigned_long`]), so one unsigned long reads one way
    /// however a caller spelled it.
    #[must_use]
    pub fn to_json(&self) -> ::serde_json::Value {
        let mut object = ::serde_json::Map::new();
        if let Some(s) = self.s.as_ref() {
            object.insert("S".to_string(), ::serde_json::Value::from(s.as_str()));
        }
        if let Some(b) = self.b {
            object.insert("B".to_string(), ::serde_json::Value::from(b));
        }
        if let Some(i) = self.i {
            object.insert("I".to_string(), ::serde_json::Value::from(i));
        }
        if let Some(l) = self.l {
            object.insert("L".to_string(), ::serde_json::Value::from(l));
        }
        if let Some(d) = self.d {
            object.insert("D".to_string(), double_json(d));
        }
        if let Some(bin) = self.bin.as_ref() {
            object.insert(
                "BIN".to_string(),
                ::serde_json::Value::from(::aws_smithy_types::base64::encode(bin)),
            );
        }
        if let Some(ul) = self.ul.as_ref() {
            object.insert(
                "UL".to_string(),
                ::serde_json::Value::from(canonical_unsigned_long(ul)),
            );
        }
        ::serde_json::Value::Object(object)
    }
}

/// The canonical decimal of an unsigned long.
///
/// `UL` is "an attribute of type unsigned long" carried as a DECIMAL STRING
/// (`UnsignedLongParameterValue`, `length 1..20`, `pattern ^[0-9]*$`), so what the
/// parameter holds is the NUMBER those digits spell: `0042` and `42` are one value, and
/// the one a command execution carries is that value's own decimal form. Digits the
/// shape's pattern would not admit are carried through unchanged — a value no
/// `UnsignedLongParameterValue` can hold is not one to reinterpret.
fn canonical_unsigned_long(digits: &str) -> String {
    digits
        .parse::<u128>()
        .map_or_else(|_| digits.to_string(), |value| value.to_string())
}

/// A `double` as the JSON protocols spell it. JSON has a numeric literal for every
/// FINITE double and none at all for the three non-finite ones, which the JSON
/// protocols carry as the strings `"NaN"`, `"Infinity"` and `"-Infinity"` — the very
/// spelling the request reader accepted such a value in, since the member declares no
/// range that would keep one out. Rendering a non-finite double as a number instead
/// writes JSON `null`, a DIFFERENT value: the parameter the caller sent would be gone
/// from the document the device fetches, and two requests carrying two different
/// values would read alike.
fn double_json(value: f64) -> ::serde_json::Value {
    match ::serde_json::Number::from_f64(value) {
        Some(number) => ::serde_json::Value::Number(number),
        None if value.is_nan() => ::serde_json::Value::from("NaN"),
        None if value.is_sign_positive() => ::serde_json::Value::from("Infinity"),
        None => ::serde_json::Value::from("-Infinity"),
    }
}

/// One command's entry in the index: the facts a reader DECIDES on, the payload a
/// device is handed, and the values the command declares for its parameters.
///
/// The parts are kept apart in the public API — [`CommandFacts`] stays a small `Copy`
/// decision record, while a payload is bytes — so a reader that only has to judge a
/// request never copies a payload to do it.
#[derive(Debug, Clone, Default)]
struct CommandEntry {
    facts: CommandFacts,
    payload: Option<CommandPayload>,
    parameter_defaults: BTreeMap<String, CommandParameterValue>,
}

/// How the IoT commands surface words a command execution that cannot be found.
///
/// The sentence is fixed around the `executionId` the caller addressed, and it is the
/// same one wherever the answer is given — the control plane's `GetCommandExecution`
/// (404 `ResourceNotFoundException`) and a device's own report on an execution's reserved
/// MQTT response topic ([`crate::iot_mqtt_broker::commands`]) — so one missing execution
/// reads one way.
#[must_use]
pub fn command_execution_not_found_message(execution_id: &str) -> String {
    format!("Command execution {execution_id} cannot be found.")
}

/// Why registering a command was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegisterRefusal {
    /// A command with this ARN is already registered: the caller is creating a
    /// command that exists, which its service reports as a conflict.
    AlreadyRegistered,
    /// The index already holds [`MAX_REGISTERED_COMMANDS`] commands.
    QuotaExceeded,
}

impl std::fmt::Display for RegisterRefusal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AlreadyRegistered => formatter.write_str("the command already exists"),
            Self::QuotaExceeded => write!(
                formatter,
                "the maximum of {MAX_REGISTERED_COMMANDS} commands is already reached"
            ),
        }
    }
}

/// The commands that exist, each with the facts a reader outside the control plane
/// decides on.
///
/// `BTreeMap` (not `HashMap`) so the index has one deterministic order: an index
/// whose content is printed in a log or walked by a future lister must not
/// reorder itself between two runs holding the same commands.
#[derive(Debug, Default)]
pub struct IotCommandRegistry {
    commands: BTreeMap<String, CommandEntry>,
}

impl IotCommandRegistry {
    /// Whether a command with this ARN exists.
    ///
    /// Comparison is exact: an ARN carries the partition, region and account the
    /// command was created in, so a command created in one region is not the
    /// command another region's ARN names.
    #[must_use]
    pub fn contains(&self, command_arn: &str) -> bool {
        self.commands.contains_key(command_arn)
    }

    /// The facts of the command `command_arn` names, or `None` when no such command
    /// exists — the one lookup a reader outside the control plane needs, so
    /// "does it exist?" and "what may be asked of it?" are one answer and cannot
    /// disagree.
    #[must_use]
    pub fn facts(&self, command_arn: &str) -> Option<CommandFacts> {
        self.commands.get(command_arn).map(|entry| entry.facts)
    }

    /// The PAYLOAD the command `command_arn` names hands its device, or `None` when no
    /// such command exists or its create supplied no literal payload — see
    /// [`CommandPayload`].
    #[must_use]
    pub fn payload(&self, command_arn: &str) -> Option<CommandPayload> {
        self.commands.get(command_arn)?.payload.clone()
    }

    /// The same payload, BORROWED — for a reader that has to decide something from the
    /// content type (which topic the payload goes out on) before it copies the bytes, so
    /// a payload that is not going anywhere costs nothing.
    #[must_use]
    pub fn payload_ref(&self, command_arn: &str) -> Option<&CommandPayload> {
        self.commands.get(command_arn)?.payload.as_ref()
    }

    /// Record the payload the command `command_arn` names hands its device, reporting
    /// whether such a command exists.
    ///
    /// It is set BESIDE [`Self::register`] rather than through it so that registering a
    /// command stays the one small call every reader of the index already makes; a
    /// command that does not exist records nothing, because a payload is a fact about a
    /// command and not an entry of its own.
    pub fn set_payload(&mut self, command_arn: &str, payload: Option<CommandPayload>) -> bool {
        match self.commands.get_mut(command_arn) {
            Some(entry) => {
                entry.payload = payload;
                true
            }
            None => false,
        }
    }

    /// The value every parameter of the command `command_arn` names assumes when a
    /// start assigns it none, by parameter NAME — empty for a command that declares no
    /// parameter with a value of its own, and for a command that does not exist.
    ///
    /// `CommandParameter$defaultValue` is "the default value used to describe the
    /// command. This is the value assumed by the parameter if no other value is
    /// assigned to it", so these are the values an execution of the command carries
    /// for the parameters its start did not supply. The reader is
    /// `iot-jobs-data:StartCommandExecution`, in another crate, which is why they are
    /// recorded here rather than only on the command's own record.
    #[must_use]
    pub fn parameter_defaults(
        &self,
        command_arn: &str,
    ) -> BTreeMap<String, CommandParameterValue> {
        self.commands
            .get(command_arn)
            .map(|entry| entry.parameter_defaults.clone())
            .unwrap_or_default()
    }

    /// Record the value each parameter of the command `command_arn` names assumes when
    /// a start assigns it none, reporting whether such a command exists.
    ///
    /// Set BESIDE [`Self::register`] for the same reason [`Self::set_payload`] is: a
    /// command's declared parameters are a fact about a command and not an entry of its
    /// own, and a command that does not exist records nothing.
    pub fn set_parameter_defaults(
        &mut self,
        command_arn: &str,
        parameter_defaults: BTreeMap<String, CommandParameterValue>,
    ) -> bool {
        match self.commands.get_mut(command_arn) {
            Some(entry) => {
                entry.parameter_defaults = parameter_defaults;
                true
            }
            None => false,
        }
    }

    /// Record that the command `command_arn` names exists, with the facts its create
    /// decided, within the index's bound; `Err` says why a caller's create cannot be
    /// recorded.
    pub fn register(
        &mut self,
        command_arn: &str,
        facts: CommandFacts,
    ) -> Result<(), RegisterRefusal> {
        if self.commands.contains_key(command_arn) {
            return Err(RegisterRefusal::AlreadyRegistered);
        }
        if self.commands.len() >= MAX_REGISTERED_COMMANDS {
            return Err(RegisterRefusal::QuotaExceeded);
        }
        self.commands.insert(
            command_arn.to_string(),
            CommandEntry {
                facts,
                ..CommandEntry::default()
            },
        );
        Ok(())
    }

    /// Record that the command `command_arn` names is (or is no longer) deprecated,
    /// reporting whether such a command exists. A command that does not exist records
    /// nothing: the control plane refuses that update itself.
    pub fn set_deprecated(&mut self, command_arn: &str, deprecated: bool) -> bool {
        match self.commands.get_mut(command_arn) {
            Some(entry) => {
                entry.facts.deprecated = deprecated;
                true
            }
            None => false,
        }
    }

    /// Forget the command `command_arn` names, reporting whether it existed.
    pub fn remove(&mut self, command_arn: &str) -> bool {
        self.commands.remove(command_arn).is_some()
    }

    /// How many commands exist.
    #[must_use]
    pub fn len(&self) -> usize {
        self.commands.len()
    }

    /// Whether no command exists.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of the payload table: the case, the command's ARN, and the payload its
    /// create recorded (`None` for a create that supplied none).
    type PayloadRow = (&'static str, &'static str, Option<CommandPayload>);

    /// A static-payload command, as `CreateCommand` registers one created with a
    /// literal `payload`.
    const STATIC: CommandFacts = CommandFacts {
        static_payload: true,
        deprecated: false,
    };

    /// A fresh index knows no command, whatever ARN is asked about; one
    /// registered ARN is known and its neighbours are not.
    #[test]
    fn only_a_registered_arn_exists() {
        let mut registry = IotCommandRegistry::default();

        // (case, arn, exists once the FIRST row's ARN is registered)
        let rows: [(&str, &str, bool); 4] = [
            (
                "the registered command",
                "arn:aws:iot:us-east-1:111122223333:command/reboot",
                true,
            ),
            (
                "another command id",
                "arn:aws:iot:us-east-1:111122223333:command/restart",
                false,
            ),
            (
                "the same id in another region",
                "arn:aws:iot:eu-west-1:111122223333:command/reboot",
                false,
            ),
            (
                "the same id in another partition",
                "arn:aws-cn:iot:cn-north-1:111122223333:command/reboot",
                false,
            ),
        ];

        for (case, arn, _) in rows {
            assert!(
                !registry.contains(arn),
                "case {case:?}: an empty index must know no command, but it knows {arn:?}"
            );
        }

        registry
            .register(rows[0].1, STATIC)
            .unwrap_or_else(|refusal| panic!("registering the first command: {refusal}"));

        for (case, arn, expected) in rows {
            let actual = registry.contains(arn);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected contains({arn:?}) == {expected}, got {actual}"
            );
            let facts = registry.facts(arn);
            assert_eq!(
                facts.is_some(),
                expected,
                "case {case:?}: the facts of {arn:?} are known exactly when it exists, got \
                 {facts:?}"
            );
        }
    }

    /// The facts are the ones the registering create decided, and a deprecation is
    /// recorded on the command it names and on no other.
    #[test]
    fn the_facts_of_a_command_are_the_ones_its_owner_recorded() {
        let mut registry = IotCommandRegistry::default();

        // (case, arn, the facts the create decided)
        let rows: [(&str, &str, CommandFacts); 2] = [
            (
                "a command created with a literal payload",
                "arn:aws:iot:us-east-1:111122223333:command/reboot",
                STATIC,
            ),
            (
                "a command created with a payload template",
                "arn:aws:iot:us-east-1:111122223333:command/set-temperature",
                CommandFacts::default(),
            ),
        ];

        for (case, arn, facts) in rows {
            registry
                .register(arn, facts)
                .unwrap_or_else(|refusal| panic!("case {case:?}: registering it: {refusal}"));
        }
        for (case, arn, expected) in rows {
            let actual = registry.facts(arn);
            assert_eq!(
                actual,
                Some(expected),
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }

        // (case, the command deprecated, whether it exists, the expected flag per row)
        assert!(
            registry.set_deprecated(rows[0].1, true),
            "deprecating a command that exists reports it existed"
        );
        assert_eq!(
            (
                registry.facts(rows[0].1).map(|facts| facts.deprecated),
                registry.facts(rows[1].1).map(|facts| facts.deprecated),
            ),
            (Some(true), Some(false)),
            "a deprecation is recorded on the command it names and on no other, got {registry:?}"
        );
        assert!(
            registry.set_deprecated(rows[0].1, false),
            "undeprecating it reports it existed"
        );
        assert_eq!(
            registry.facts(rows[0].1).map(|facts| facts.deprecated),
            Some(false),
            "an undeprecated command is one new executions may be created from again, got \
             {registry:?}"
        );
        assert!(
            !registry.set_deprecated("arn:aws:iot:us-east-1:111122223333:command/absent", true),
            "deprecating a command that does not exist records nothing"
        );
        assert!(
            registry
                .facts("arn:aws:iot:us-east-1:111122223333:command/absent")
                .is_none(),
            "and leaves it non-existent, got {registry:?}"
        );
    }

    /// The payload a command hands its device is the one its create recorded, is kept
    /// per command, and goes away with the command.
    ///
    /// The rows span what the rule generalises over: a payload with a content type, one
    /// without, an EMPTY payload (a command whose create supplied no literal payload at
    /// all), and a payload of bytes that are no text.
    #[test]
    fn the_payload_of_a_command_is_the_one_its_owner_recorded() {
        let mut registry = IotCommandRegistry::default();

        // (case, arn, the payload the create recorded)
        let rows: [PayloadRow; 4] = [
            (
                "a JSON payload",
                "arn:aws:iot:us-east-1:111122223333:command/reboot",
                Some(CommandPayload {
                    content: br#"{"action":"reboot"}"#.to_vec(),
                    content_type: Some("application/json".to_string()),
                }),
            ),
            (
                "a payload with no content type",
                "arn:aws:iot:us-east-1:111122223333:command/blink",
                Some(CommandPayload {
                    content: b"blink".to_vec(),
                    content_type: None,
                }),
            ),
            (
                "a command created with no literal payload",
                "arn:aws:iot:us-east-1:111122223333:command/set-temperature",
                None,
            ),
            (
                "a payload of bytes that are no text",
                "arn:aws:iot:us-east-1:111122223333:command/firmware",
                Some(CommandPayload {
                    content: vec![0x00, 0x9f, 0x10, 0xff],
                    content_type: Some("application/octet-stream".to_string()),
                }),
            ),
        ];

        for (case, arn, payload) in &rows {
            assert!(
                !registry.set_payload(arn, payload.clone()),
                "case {case:?}: a command that does not exist records no payload"
            );
            registry
                .register(arn, CommandFacts::default())
                .unwrap_or_else(|refusal| panic!("case {case:?}: registering it: {refusal}"));
            assert!(
                registry.set_payload(arn, payload.clone()),
                "case {case:?}: recording the payload of a registered command reports it exists"
            );
        }
        for (case, arn, expected) in &rows {
            let actual = registry.payload(arn);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }

        let (case, arn, _) = rows[0];
        assert!(registry.remove(arn), "case {case:?}: removing it reports it existed");
        assert!(
            registry.payload(arn).is_none(),
            "case {case:?}: a removed command hands no payload to anything, got {:?}",
            registry.payload(arn)
        );
        assert_eq!(
            registry.payload("arn:aws:iot:us-east-1:111122223333:command/absent"),
            None,
            "a command that never existed has no payload"
        );
    }

    /// A parameter value renders as the members the model names on the wire, one entry
    /// per member the value sets and none for a member it does not.
    ///
    /// The rows differ along what the rule generalises over: which member is set, and —
    /// for the three members whose JSON form is not the value itself — a blob's bytes, a
    /// double JSON has no literal for, and an unsigned long's spelling (leading zeros and
    /// the full declared width of `UnsignedLongParameterValue`, `length 1..20`, which no
    /// JSON number carries).
    #[test]
    fn a_parameter_value_renders_as_the_members_the_model_names() {
        // (case, the value, the JSON a job document carries it as)
        let rows: Vec<(&str, CommandParameterValue, ::serde_json::Value)> = vec![
            (
                "a string",
                CommandParameterValue {
                    s: Some("eco".to_string()),
                    ..CommandParameterValue::default()
                },
                ::serde_json::json!({"S": "eco"}),
            ),
            (
                "a boolean",
                CommandParameterValue {
                    b: Some(false),
                    ..CommandParameterValue::default()
                },
                ::serde_json::json!({"B": false}),
            ),
            (
                "a 32-bit integer",
                CommandParameterValue {
                    i: Some(-7),
                    ..CommandParameterValue::default()
                },
                ::serde_json::json!({"I": -7}),
            ),
            (
                "a long",
                CommandParameterValue {
                    l: Some(9_000_000_000),
                    ..CommandParameterValue::default()
                },
                ::serde_json::json!({"L": 9_000_000_000_i64}),
            ),
            (
                "a double",
                CommandParameterValue {
                    d: Some(0.5),
                    ..CommandParameterValue::default()
                },
                ::serde_json::json!({"D": 0.5}),
            ),
            (
                "a double JSON has no literal for",
                CommandParameterValue {
                    d: Some(f64::INFINITY),
                    ..CommandParameterValue::default()
                },
                ::serde_json::json!({"D": "Infinity"}),
            ),
            (
                "a blob, which the wire carries base64",
                CommandParameterValue {
                    bin: Some(vec![0x00, 0x01, 0x02]),
                    ..CommandParameterValue::default()
                },
                ::serde_json::json!({"BIN": "AAEC"}),
            ),
            (
                "an unsigned long at the full declared width",
                CommandParameterValue {
                    ul: Some("99999999999999999999".to_string()),
                    ..CommandParameterValue::default()
                },
                ::serde_json::json!({"UL": "99999999999999999999"}),
            ),
            (
                "an unsigned long spelled with leading zeros",
                CommandParameterValue {
                    ul: Some("0042".to_string()),
                    ..CommandParameterValue::default()
                },
                ::serde_json::json!({"UL": "42"}),
            ),
            (
                "an unsigned long spelled as zeros only",
                CommandParameterValue {
                    ul: Some("0000000000000000000".to_string()),
                    ..CommandParameterValue::default()
                },
                ::serde_json::json!({"UL": "0"}),
            ),
            (
                "the largest unsigned long a 64-bit field holds",
                CommandParameterValue {
                    ul: Some("18446744073709551615".to_string()),
                    ..CommandParameterValue::default()
                },
                ::serde_json::json!({"UL": "18446744073709551615"}),
            ),
            (
                "a value that sets no member",
                CommandParameterValue::default(),
                ::serde_json::json!({}),
            ),
        ];

        for (case, value, expected) in &rows {
            let actual = value.to_json();
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected}, got {actual}"
            );
            assert_eq!(
                value.is_set(),
                *expected != ::serde_json::json!({}),
                "case {case:?}: a value is set exactly when it renders a member, got \
                 {actual}"
            );
        }
    }

    /// The value a parameter assumes when a start assigns it none is the one its
    /// command's create recorded, is kept per command, and goes away with the command.
    #[test]
    fn the_declared_parameter_values_of_a_command_are_the_ones_its_owner_recorded() {
        let mut registry = IotCommandRegistry::default();
        let reboot = "arn:aws:iot:us-east-1:111122223333:command/reboot";
        let blink = "arn:aws:iot:us-east-1:111122223333:command/blink";
        // A parameter NAME is `CommandParameterName` (`^[.$a-zA-Z0-9_-]+$`), so a dotted
        // name is as much a name as a plain one.
        let declared = BTreeMap::from([
            (
                "mode".to_string(),
                CommandParameterValue {
                    s: Some("eco".to_string()),
                    ..CommandParameterValue::default()
                },
            ),
            (
                "pump.rate_1-a".to_string(),
                CommandParameterValue {
                    ul: Some("42".to_string()),
                    ..CommandParameterValue::default()
                },
            ),
        ]);

        assert!(
            !registry.set_parameter_defaults(reboot, declared.clone()),
            "a command that does not exist records no declared value"
        );
        for arn in [reboot, blink] {
            registry
                .register(arn, CommandFacts::default())
                .unwrap_or_else(|refusal| panic!("registering {arn}: {refusal}"));
        }
        assert!(
            registry.set_parameter_defaults(reboot, declared.clone()),
            "recording the declared values of a registered command reports it exists"
        );
        assert_eq!(
            registry.parameter_defaults(reboot),
            declared,
            "case {reboot:?}: expected the declared values the create recorded, got {:?}",
            registry.parameter_defaults(reboot)
        );
        assert_eq!(
            registry.parameter_defaults(blink),
            BTreeMap::new(),
            "case {blink:?}: a command whose create declared none assumes none, got {:?}",
            registry.parameter_defaults(blink)
        );

        assert!(registry.remove(reboot), "removing the command reports it existed");
        assert_eq!(
            registry.parameter_defaults(reboot),
            BTreeMap::new(),
            "a removed command declares nothing, got {:?}",
            registry.parameter_defaults(reboot)
        );
    }

    /// Registering is idempotent-refusing (a second create of one command is a
    /// conflict), removal takes the command back out, and the index is bounded.
    #[test]
    fn registering_is_bounded_and_reversible() {
        let mut registry = IotCommandRegistry::default();
        let arn = "arn:aws:iot:us-east-1:111122223333:command/reboot";

        assert_eq!(
            registry.register(arn, STATIC),
            Ok(()),
            "the first register succeeds"
        );
        assert_eq!(
            registry.register(arn, CommandFacts::default()),
            Err(RegisterRefusal::AlreadyRegistered),
            "case {arn:?}: a second register of one command is a conflict"
        );
        assert_eq!(
            registry.facts(arn),
            Some(STATIC),
            "case {arn:?}: a refused register leaves the command's facts as they were"
        );
        assert!(registry.remove(arn), "case {arn:?}: removing it reports it existed");
        assert!(
            !registry.contains(arn) && registry.is_empty(),
            "case {arn:?}: a removed command no longer exists, got len {}",
            registry.len()
        );
        assert!(
            !registry.remove(arn),
            "case {arn:?}: removing it twice reports it was already gone"
        );

        for index in 0..MAX_REGISTERED_COMMANDS {
            let arn = format!("arn:aws:iot:us-east-1:111122223333:command/bulk-{index}");
            assert_eq!(
                registry.register(&arn, CommandFacts::default()),
                Ok(()),
                "case {arn:?}: registering command {index} of the bound must succeed"
            );
        }
        let over = "arn:aws:iot:us-east-1:111122223333:command/over-the-bound";
        assert_eq!(
            registry.register(over, CommandFacts::default()),
            Err(RegisterRefusal::QuotaExceeded),
            "case {over:?}: the command past the bound is refused, got len {}",
            registry.len()
        );
        assert_eq!(
            registry.len(),
            MAX_REGISTERED_COMMANDS,
            "a refused register stores nothing"
        );
    }
}
