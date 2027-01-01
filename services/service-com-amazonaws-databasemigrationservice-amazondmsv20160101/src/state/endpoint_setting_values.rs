// SPDX-License-Identifier: CC0-1.0

//! How DMS reads the VALUE of an endpoint setting whose set of values the model publishes, and
//! what it answers for a value that set does not carry.
//!
//! # The rule
//!
//! An endpoint's engine-specific settings reach DMS in two forms — the engine's own settings
//! structure (`MicrosoftSQLServerSettings`, `KinesisSettings`, …) and the name-value bag of
//! `ExtraConnectionAttributes` ([`super::connection_attributes`]) — and DMS holds a setting to
//! the same set of values in both, reading a value by the form it was carried in:
//!
//! * a setting of the engine's own structure is read WITHOUT REGARD TO CASE, which is how DMS's
//!   own documentation writes those values: "The message format is JSON (default) or
//!   JSON_UNFORMATTED (a single line with no tab)" (`KinesisSettings$MessageFormat`), whose set
//!   is `json` and `json-unformatted` ([`admitted_setting_value`]);
//! * an ATTRIBUTE's value, the text form of the same setting, is read by its letters and digits
//!   — the attributes DMS documents are written with other word separators than the model
//!   publishes, `safeguardPolicy=RELY_ON_SQL_SERVER_REPLICATION_AGENT` for a set spelling that
//!   policy `rely-on-sql-server-replication-agent` and `authMechanism=scram-sha-1` for one
//!   spelling that mechanism `scram_sha_1` ([`admitted_attribute_value`]).
//!
//! What the endpoint then holds is the spelling the model publishes, whichever form carried it.
//!
//! A value no member of the set names at all is one the service will not accept, wherever it
//! was carried, and WHICH refusal it comes back as is a fact about the setting
//! ([`refused_setting_value`]): the endpoint-settings layer's own sentence for a field's value,
//! the credential-combination refusal for the settings DMS reads together with the user name
//! and the password ([`CREDENTIAL_SETTINGS`]), and its own sentence for the authentication
//! METHOD, which DMS states without naming a field at all
//! ([`INVALID_AUTHENTICATION_METHOD_MESSAGE`]).
//!
//! The authentication method is also the one setting a value is not refused for merely by being
//! outside what the ENGINE offers: DMS publishes the same setting across the engines that offer
//! a choice, with a different pair of methods each (`MySQLAuthenticationMethod` and
//! `PostgreSQLAuthenticationMethod` -> password, iam; `OracleAuthenticationMethod` and
//! `SqlServerAuthenticationMethod` -> password, kerberos). Where the engine's own set offers the
//! Amazon Web Services identity method — the authentication DMS itself has to arrange — the
//! method is held to that set; where its alternative is one the STORE arranges, any other value
//! is read as the password login ([`authentication_method_read_at`]).

use super::endpoint_setting_catalog::published_setting_value_set;

/// The ROLE word DMS writes into the endpoint-settings sentence.
///
/// Fixed text, not the role the request declared the endpoint in: DMS words the refusal of a
/// setting carried on a TARGET endpoint with this same word (recorded for the message format of
/// a Kinesis target and for the encoding type of an Amazon S3 target, both of which are settings
/// no source endpoint has at all).
const SETTINGS_ROLE_WORD: &str = "source";

/// What DMS answers a value an endpoint settings field does not admit.
///
/// Fixed text — "Invalid value provided for ", " source field " — around two variable parts,
/// both of which come from the request: the settings structure the value was carried in as the
/// model spells that shape, and the field inside it as DMS spells it (the lower camel the wire
/// reads an attribute under).
#[must_use]
pub fn endpoint_setting_value_message(settings: &str, field: &str) -> String {
    format!("Invalid value provided for {settings} {SETTINGS_ROLE_WORD} field {field}")
}

/// What DMS answers a value one of an endpoint's CREDENTIAL settings does not admit: one
/// sentence of fixed text, with no variable part at all — neither the settings structure nor
/// the field is named, because the refusal is about the credentials as a whole.
pub const INVALID_CREDENTIAL_SETTINGS_MESSAGE: &str = "Invalid credential settings provided.";

/// The settings that select HOW DMS authenticates to the store, each as
/// `(settings structure, field as the wire reads it)`.
///
/// These are not read on their own: "when set to \"no\", user name and password parameters are
/// not used and can be empty" (`MongoDbSettings$AuthType`) and "This setting isn't used when
/// AuthType is set to \"no\"" (`$AuthMechanism`) make each of them one half of a rule over the
/// endpoint's user name and password, and a Redis endpoint's own authentication type is read
/// with the user name and auth token beside it (`RedisSettings$AuthType`). So a value one of
/// them does not admit is a credential combination DMS will not accept rather than one field's
/// bad value.
pub const CREDENTIAL_SETTINGS: [(&str, &str); 3] = [
    ("MongoDbSettings", "authType"),
    ("MongoDbSettings", "authMechanism"),
    ("RedisSettings", "authType"),
];

/// Whether `field` of `settings` is one of the settings DMS reads with the endpoint's
/// credentials ([`CREDENTIAL_SETTINGS`]).
#[must_use]
pub fn is_credential_setting(settings: &str, field: &str) -> bool {
    CREDENTIAL_SETTINGS.iter().any(|(structure, credential)| {
        *structure == settings && credential.eq_ignore_ascii_case(field)
    })
}

/// The setting that selects WHICH authentication an engine that offers a choice is reached
/// with, as the model names it on each of those engines' settings structures
/// (`MySQLSettings$AuthenticationMethod` and the same member of `PostgreSQLSettings`,
/// `OracleSettings` and `MicrosoftSQLServerSettings`).
pub const AUTHENTICATION_METHOD_SETTING: &str = "AuthenticationMethod";

/// What DMS answers an authentication method the endpoint's engine does not offer: one sentence
/// of fixed text, naming neither the method, the engine nor the field it was carried in.
pub const INVALID_AUTHENTICATION_METHOD_MESSAGE: &str = "Invalid Authentication Method";

/// The authentication DMS itself has to arrange rather than the store: the Amazon Web Services
/// identity method, as the engines that offer it publish it (`MySQLAuthenticationMethod` and
/// `PostgreSQLAuthenticationMethod` -> password, iam).
const IDENTITY_AUTHENTICATION_METHOD: &str = "iam";

/// How DMS reads the authentication method a request carried for an endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthenticationMethodRead {
    /// A method the engine offers, as the model spells it.
    Offered(&'static str),
    /// A value the engine offers no method of that name for, read as the login the endpoint's
    /// own user name and password make: an engine whose alternative to that login is one the
    /// STORE arranges holds the password login rather than refusing the request.
    PasswordLogin,
    /// A value the engine will not take ([`INVALID_AUTHENTICATION_METHOD_MESSAGE`]).
    Refused,
}

impl AuthenticationMethodRead {
    /// The method the endpoint holds, or `None` for a value DMS refuses.
    #[must_use]
    pub fn held(self) -> Option<&'static str> {
        match self {
            Self::Offered(offered) => Some(offered),
            Self::PasswordLogin => Some(super::DEFAULT_AUTHENTICATION_METHOD),
            Self::Refused => None,
        }
    }
}

/// How an endpoint whose engine offers `admitted` reads the authentication method `carried`.
///
/// The method is held to the engine's own set where that set offers the Amazon Web Services
/// identity method ([`IDENTITY_AUTHENTICATION_METHOD`]), which is the authentication DMS itself
/// has to arrange for the endpoint. An engine whose alternative is one the STORE arranges
/// (`kerberos`) reads any other value as the password login, which is also what DMS reports for
/// an endpoint created without a method ([`super::DEFAULT_AUTHENTICATION_METHOD`]).
#[must_use]
pub fn authentication_method_read_at(
    admitted: &[&'static str],
    carried: &str,
) -> AuthenticationMethodRead {
    if let Some(offered) = admitted_setting_value(admitted, carried) {
        return AuthenticationMethodRead::Offered(offered);
    }
    let identity = admitted
        .iter()
        .any(|method| names_one_thing(method, IDENTITY_AUTHENTICATION_METHOD));
    match identity {
        true => AuthenticationMethodRead::Refused,
        false => AuthenticationMethodRead::PasswordLogin,
    }
}

/// Which refusal DMS answers a value one of its endpoint settings does not admit with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefusedSettingValue {
    /// A field whose value the service will not accept, stated in the endpoint-settings layer's
    /// own sentence over the settings structure and the field
    /// ([`endpoint_setting_value_message`]).
    Field {
        /// The settings structure as the model spells that shape.
        settings: String,
        /// The field as the wire reads it.
        field: String,
    },
    /// An authentication method the endpoint's engine does not offer.
    AuthenticationMethod,
    /// A credential combination DMS will not accept.
    Credentials,
}

impl RefusedSettingValue {
    /// The sentence DMS states this refusal in.
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::Field { settings, field } => endpoint_setting_value_message(settings, field),
            Self::AuthenticationMethod => INVALID_AUTHENTICATION_METHOD_MESSAGE.to_string(),
            Self::Credentials => INVALID_CREDENTIAL_SETTINGS_MESSAGE.to_string(),
        }
    }

    /// Whether DMS answers this refusal as a credential COMBINATION, which carries another error
    /// code than a value the service will not accept.
    #[must_use]
    pub fn is_credential_combination(&self) -> bool {
        matches!(self, Self::Credentials)
    }
}

/// The refusal DMS answers a value the setting `field` of `settings` does not admit with, where
/// `settings` is the structure as the model spells it and `field` the setting as the wire reads
/// it.
#[must_use]
pub fn refused_setting_value(settings: &str, field: &str) -> RefusedSettingValue {
    if is_credential_setting(settings, field) {
        return RefusedSettingValue::Credentials;
    }
    if field.eq_ignore_ascii_case(&as_the_wire_reads_it(AUTHENTICATION_METHOD_SETTING)) {
        return RefusedSettingValue::AuthenticationMethod;
    }
    RefusedSettingValue::Field {
        settings: settings.to_string(),
        field: field.to_string(),
    }
}

/// Whether `published` and `carried` name ONE thing: a setting, or the structure that carries
/// one, is named by its letters and digits alone — the model spells a setting with a leading
/// capital (`MySQLSettings$EventsPollInterval`) while the member's own doc writes the attribute
/// a caller sends in lower camel ("Example: `eventsPollInterval=5;`"), and those are the same
/// setting.
#[must_use]
pub fn names_one_thing(published: &str, carried: &str) -> bool {
    letters_and_digits(published) == letters_and_digits(carried)
}

/// The value of `admitted` that `carried` names, as the model spells it, or `None` for a value
/// no member of the set names.
///
/// The comparison is WITHOUT regard to case: DMS's own documentation writes the values of one
/// and the same setting in two cases — "The message format is JSON (default) or JSON_UNFORMATTED"
/// (`KinesisSettings$MessageFormat`), whose set is `json` and `json-unformatted` — and what the
/// endpoint holds is the spelling the model publishes.
#[must_use]
pub fn admitted_setting_value(admitted: &[&'static str], carried: &str) -> Option<&'static str> {
    admitted
        .iter()
        .copied()
        .find(|value| value.eq_ignore_ascii_case(carried))
}

/// The value of `admitted` that the ATTRIBUTE `carried` names, as the model spells it, or `None`
/// for a value no member of the set names.
///
/// The bag is DMS's own text form of the same settings, and its documented values are written
/// with other word separators than the model publishes: `safeguardPolicy=RELY_ON_SQL_SERVER_
/// REPLICATION_AGENT` for a set spelling that policy `rely-on-sql-server-replication-agent`, and
/// `authMechanism=scram-sha-1` for one spelling that mechanism `scram_sha_1`. So an attribute's
/// value is read by its letters and digits, as its NAME is.
#[must_use]
pub fn admitted_attribute_value(admitted: &[&'static str], carried: &str) -> Option<&'static str> {
    admitted
        .iter()
        .copied()
        .find(|value| names_one_thing(value, carried))
}

/// `value`'s letters and digits, lower-cased: every other character is what the spellings of one
/// value differ in.
fn letters_and_digits(value: &str) -> String {
    value
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .map(|character| character.to_ascii_lowercase())
        .collect()
}

/// `member` as the WIRE reads it: the model's name with its first character lower-cased, which
/// is the spelling DMS states a settings field by and the one an attribute bag carries.
#[must_use]
pub fn as_the_wire_reads_it(member: &str) -> String {
    let mut characters = member.chars();
    match characters.next() {
        Some(first) => first.to_lowercase().chain(characters).collect(),
        None => String::new(),
    }
}

/// Refuse `value` where the setting `name` of `engine_name` publishes a set of values and
/// `value` names none DMS reads it as.
///
/// Generic over the operation's modelled error enum, exactly as the guard over an attribute
/// bag's names is ([`super::connection_attributes::check_connection_attributes`]), so every
/// operation that accepts settings calls it with its own error channel and none of them can
/// word this refusal differently.
///
/// The reading is silent unless the SET is known: an engine whose settings this service does
/// not carry, a name that is no setting of that engine, and a setting the model constrains to
/// no set ground no refusal.
pub fn check_setting_value<E>(
    engine_name: &str,
    name: &str,
    value: &str,
) -> Result<(), crate::scaffolded::Scaffolded<E>> {
    let Some(settings) = super::endpoint_settings_schema(engine_name) else {
        return Ok(());
    };
    let Some((member, admitted)) = published_setting_value_set(settings, name) else {
        return Ok(());
    };
    let read = match member == AUTHENTICATION_METHOD_SETTING {
        true => authentication_method_read_at(admitted, value).held(),
        false => admitted_attribute_value(admitted, value),
    };
    if read.is_some() {
        return Ok(());
    }
    let refused = refused_setting_value(
        settings.shape_id().shape_name(),
        &as_the_wire_reads_it(member),
    );
    Err(match refused.is_credential_combination() {
        true => crate::scaffolded::Scaffolded::invalid_parameter_combination(refused.message()),
        false => crate::scaffolded::Scaffolded::invalid_parameter_value(refused.message()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::scaffolded::SyntheticFault;

    /// The error channel a test drives the guard through: it is generic over an operation's
    /// modelled error enum, and no variant of one is constructed here.
    type Refusal = crate::scaffolded::Scaffolded<()>;

    /// The code and the words one refused setting value came back under, or `None` where the
    /// value was accepted.
    fn refusal(engine: &str, setting: &str, value: &str) -> Option<(&'static str, String)> {
        match check_setting_value::<()>(engine, setting, value) {
            Ok(()) => None,
            Err(Refusal::Synthetic(SyntheticFault::InvalidParameterValueException(fault))) => {
                Some(("InvalidParameterValueException", fault.message))
            }
            Err(Refusal::Synthetic(SyntheticFault::InvalidParameterCombinationException(
                fault,
            ))) => Some(("InvalidParameterCombinationException", fault.message)),
            Err(other) => panic!("expected a parameter refusal, got {other:?}"),
        }
    }

    /// How a value is read where it was carried: a setting of the engine's own structure is read
    /// without regard to CASE, and the same setting carried as an attribute by its letters and
    /// digits — the two spellings DMS's own documentation writes these values in.
    #[test]
    fn a_value_is_read_as_the_form_it_was_carried_in_reads_it() {
        // The sets are the model's own
        // (`smithy_query(query="shape",shape="MessageFormatValue,TlogAccessMode,AuthMechanismValue")`).
        let message_format: &[&str] = &["json", "json-unformatted"];
        let tlog_access: &[&str] = &["BackupOnly", "PreferBackup", "PreferTlog", "TlogOnly"];
        let mechanisms: &[&str] = &["default", "mongodb_cr", "scram_sha_1"];
        // `(case, set, value, the setting reads it as, the attribute reads it as)`.
        type ReadCase = (
            &'static str,
            &'static [&'static str],
            &'static str,
            Option<&'static str>,
            Option<&'static str>,
        );
        let cases: &[ReadCase] = &[
            (
                "the spelling the set publishes",
                message_format,
                "json",
                Some("json"),
                Some("json"),
            ),
            (
                "the case the member's own doc publishes",
                message_format,
                "JSON_UNFORMATTED",
                None,
                Some("json-unformatted"),
            ),
            (
                "the same value hyphenated, in another case",
                message_format,
                "Json-Unformatted",
                Some("json-unformatted"),
                Some("json-unformatted"),
            ),
            (
                "a mixed case of a value spelled in camel",
                tlog_access,
                "prefertlog",
                Some("PreferTlog"),
                Some("PreferTlog"),
            ),
            (
                "the dash-separated spelling the attribute's doc writes",
                mechanisms,
                "scram-sha-1",
                None,
                Some("scram_sha_1"),
            ),
            ("a value of no set at all", message_format, "avro", None, None),
            ("a value past the set's end", tlog_access, "TlogOnlyMore", None, None),
            ("no characters at all", mechanisms, "", None, None),
        ];
        for (case, admitted, carried, as_a_setting, as_an_attribute) in cases {
            let setting = admitted_setting_value(admitted, carried);
            let attribute = admitted_attribute_value(admitted, carried);
            assert_eq!(
                (setting, attribute),
                (*as_a_setting, *as_an_attribute),
                "case {case:?}: expected {as_a_setting:?} as a setting and {as_an_attribute:?} \
                 as an attribute, got {setting:?} and {attribute:?}"
            );
        }
    }

    /// One row of the table below: a case, an engine, a setting, the value carried, and the
    /// answer as `(code, words)` — or `None` where the value is accepted.
    type ValueCase = (
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        Option<(&'static str, &'static str)>,
    );

    /// The guard over one setting's value: refused where the set carries nothing the value
    /// names, under the code the class of setting decides.
    #[test]
    fn a_value_outside_the_published_set_is_refused_as_its_class() {
        const VALUE: &str = "InvalidParameterValueException";
        const COMBINATION: &str = "InvalidParameterCombinationException";
        // `(case, engine, setting, value, (code, words))`.
        let cases: &[ValueCase] = &[
            (
                "a transaction log access mode outside its set",
                "sqlserver",
                "tlogAccessMode",
                "PreferTlogBackup",
                Some((
                    VALUE,
                    "Invalid value provided for MicrosoftSQLServerSettings source field \
                     tlogAccessMode",
                )),
            ),
            (
                "the same setting named as the model spells it",
                "sqlserver",
                "TlogAccessMode",
                "PreferTlogBackup",
                Some((
                    VALUE,
                    "Invalid value provided for MicrosoftSQLServerSettings source field \
                     tlogAccessMode",
                )),
            ),
            (
                "a message format outside its set, on a target-only setting",
                "kinesis",
                "messageFormat",
                "avro",
                Some((
                    VALUE,
                    "Invalid value provided for KinesisSettings source field messageFormat",
                )),
            ),
            (
                "an encoding type outside its set",
                "s3",
                "encodingType",
                "plain-text",
                Some((
                    VALUE,
                    "Invalid value provided for S3Settings source field encodingType",
                )),
            ),
            (
                "a MongoDB authentication type, which is a credential setting",
                "mongodb",
                "authType",
                "scram",
                Some((COMBINATION, INVALID_CREDENTIAL_SETTINGS_MESSAGE)),
            ),
            (
                "the mechanism beside it",
                "mongodb",
                "authMechanism",
                "scram_sha_256",
                Some((COMBINATION, INVALID_CREDENTIAL_SETTINGS_MESSAGE)),
            ),
            (
                "a value the set carries in another spelling",
                "kinesis",
                "messageFormat",
                "JSON_UNFORMATTED",
                None,
            ),
            ("a setting the model bounds to no set", "s3", "bucketName", "anything", None),
            ("a name that is no setting of the engine", "s3", "pluginName", "anything", None),
            ("an engine this service runs no endpoint for", "sqlite", "tlogAccessMode", "x", None),
        ];
        for (case, engine, setting, value, expected) in cases {
            let refused = refusal(engine, setting, value);
            let stated = refused
                .as_ref()
                .map(|(code, words)| (*code, words.as_str()));
            assert_eq!(
                stated, *expected,
                "case {case:?}: expected {expected:?}, got {refused:?}"
            );
        }
    }

    /// The code each class of setting is refused under, which a client branches on.
    #[test]
    fn a_credential_setting_is_refused_as_a_combination_and_every_other_as_a_value() {
        let cases: &[(&str, &str, &str, bool)] = &[
            ("a MongoDB authentication type", "MongoDbSettings", "authType", true),
            ("its mechanism", "MongoDbSettings", "authMechanism", true),
            ("a Redis authentication type", "RedisSettings", "authType", true),
            ("another engine's enumerated setting", "KinesisSettings", "messageFormat", false),
            (
                "a setting of the structure that is not a credential one",
                "MongoDbSettings",
                "nestingLevel",
                false,
            ),
            ("an authentication type of no settings structure", "S3Settings", "authType", false),
        ];
        for (case, settings, field, expected) in cases {
            let read = is_credential_setting(settings, field);
            assert_eq!(
                read, *expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }

    /// The two spellings of one setting's name, each read as the other.
    #[test]
    fn a_setting_is_named_as_the_model_spells_it_and_as_the_wire_reads_it() {
        for (case, model, wire) in [
            ("a one-word setting", "Topic", "topic"),
            ("a camel-cased setting", "TlogAccessMode", "tlogAccessMode"),
            ("a setting whose name opens with an acronym", "KmsKeyId", "kmsKeyId"),
            ("no name at all", "", ""),
        ] {
            let read = as_the_wire_reads_it(model);
            assert_eq!(read, wire, "case {case:?}: expected {wire:?}, got {read:?}");
        }
    }

    /// The structures an endpoint request carries its settings in are reached by the member
    /// name the request carries them under, in either spelling of it.
    #[test]
    fn every_settings_structure_is_reached_by_the_member_it_is_carried_under() {
        for (case, member, structure) in [
            (
                "the name the model spells with the engine's own capitals",
                "MicrosoftSQLServerSettings",
                Some("MicrosoftSQLServerSettings"),
            ),
            (
                "the same name in plain camel",
                "MicrosoftSqlServerSettings",
                Some("MicrosoftSQLServerSettings"),
            ),
            ("another engine's structure", "KinesisSettings", Some("KinesisSettings")),
            ("a third", "MongoDbSettings", Some("MongoDbSettings")),
            ("the data migration API's own settings member", "Settings", None),
            (
                "a task's settings, which are no endpoint's",
                "ReplicationTaskSettings",
                None,
            ),
            ("a structure DMS manages itself", "LakehouseSettings", None),
        ] {
            let found = super::super::settings_structure_read_as(member)
                .map(|(structure, _schema)| structure);
            assert_eq!(
                found, structure,
                "case {case:?}: expected {structure:?}, got {found:?}"
            );
        }
    }
}
