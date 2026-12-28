// SPDX-License-Identifier: CC0-1.0

//! The extra connection attributes an endpoint carries, and the one guard every operation
//! that accepts them shares.
//!
//! "Additional attributes associated with the connection. Each attribute is specified as a
//! name-value pair associated by an equal sign (=). Multiple attributes are separated by a
//! semicolon (;) with no additional white space"
//! (`CreateEndpoint$ExtraConnectionAttributes`), so the member is a bag of NAMED settings
//! written into one string.
//!
//! Each name in that bag has to be a setting the endpoint's engine actually has: an
//! attribute DMS cannot place is a value the service does not accept, not a note it stores
//! and ignores. The settings an engine has are the members of that engine's settings
//! structure in the model — `MySQLSettings` for a MySQL endpoint, `PostgreSQLSettings` for
//! a PostgreSQL one, and so on — which is the same catalog `DescribeEndpointSettings`
//! publishes per engine, so the set is read off the model's own schemas
//! ([`super::endpoint_setting_catalog::endpoint_settings_schema`]) rather than written out a
//! second time here.
//!
//! One setting has two spellings: the model and the settings report name it with a leading
//! capital (`MySQLSettings$EventsPollInterval`), while the member's own doc writes it as the
//! connection attribute a caller sends ("Example: `eventsPollInterval=5;`"). They are the
//! same setting, so a name is matched against the published set WITHOUT regard to case.

use super::endpoint_setting_catalog::endpoint_settings_schema;

/// The endpoint settings `engine_name` publishes, or `None` for a value that names no
/// engine this service runs an endpoint for.
///
/// An engine the catalog does not carry publishes no set to read a name against, so an
/// attribute bag sent for one grounds no refusal: the reading is silent unless the engine
/// is one whose settings the service knows.
pub fn endpoint_setting_names(engine_name: &str) -> Option<Vec<&'static str>> {
    let schema = endpoint_settings_schema(engine_name)?;
    Some(
        schema
            .members()
            .iter()
            .filter_map(|member| member.member_name())
            .collect(),
    )
}

/// The name of each attribute an `ExtraConnectionAttributes` string carries, in the order
/// the caller wrote them.
///
/// "Each attribute is specified as a name-value pair associated by an equal sign (=).
/// Multiple attributes are separated by a semicolon (;)", so the names are what stands
/// before the first equal sign of each semicolon-separated entry. A trailing semicolon
/// leaves an empty entry, which names no attribute at all and carries nothing to refuse
/// ("Example: `eventsPollInterval=5;`" writes one).
pub fn connection_attribute_names(attributes: &str) -> impl Iterator<Item = &str> {
    attributes
        .split(';')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            entry
                .split_once('=')
                .map_or(entry, |(name, _value)| name)
                .trim()
        })
}

/// What DMS answers an extra connection attribute whose name is not one the endpoint's
/// engine publishes a setting under.
///
/// One sentence whose only variable part is the attribute NAME the request carried, quoted
/// in single quotes: the value the attribute was given has no place in it, and neither does
/// the engine or the set of names that engine does publish.
pub fn unsupported_connection_attribute_message(name: &str) -> String {
    format!("Unsupported value '{name}' for extra connection attributes")
}

/// Refuse the first attribute of `attributes` whose name is not a setting `engine_name`
/// publishes, in the order the caller wrote them, so the refusal names the first
/// unsupported attribute the request carried.
///
/// The refusal is a parameter-value fault — HTTP 400 with the error code
/// `InvalidParameterValueException`, which this service's model declares for no operation —
/// so it travels the handler's non-modelled refusal path
/// ([`crate::scaffolded::Scaffolded::invalid_parameter_value`]).
///
/// Generic over the operation's modelled error enum, so every operation that accepts an
/// attribute bag calls it with its own error channel: the guard, and the wording, are
/// shared so none of them can drift from the others.
pub fn check_connection_attributes<E>(
    engine_name: &str,
    attributes: Option<&str>,
) -> Result<(), crate::scaffolded::Scaffolded<E>> {
    let Some(attributes) = attributes else {
        return Ok(());
    };
    let Some(published) = endpoint_setting_names(engine_name) else {
        return Ok(());
    };
    match connection_attribute_names(attributes).find(|name| {
        !published
            .iter()
            .any(|setting| setting.eq_ignore_ascii_case(name))
    }) {
        Some(name) => Err(crate::scaffolded::Scaffolded::invalid_parameter_value(
            unsupported_connection_attribute_message(name),
        )),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The error channel a test drives the guard through: the guard is generic over an
    /// operation's modelled error enum, and no variant of one is constructed here.
    type Refusal = crate::scaffolded::Scaffolded<()>;

    /// The message a refused bag produced, or `None` where the bag was accepted.
    fn refusal(engine_name: &str, attributes: &str) -> Option<String> {
        match check_connection_attributes::<()>(engine_name, Some(attributes)) {
            Ok(()) => None,
            Err(Refusal::Synthetic(
                crate::scaffolded::SyntheticFault::InvalidParameterValueException(error),
            )) => Some(error.message),
            Err(other) => panic!("expected a parameter-value refusal, got {other:?}"),
        }
    }

    #[test]
    fn every_engine_an_endpoint_can_be_created_for_publishes_its_settings() {
        for engine in super::super::ENDPOINT_ENGINES {
            let published = endpoint_setting_names(engine.engine_name);
            assert!(
                published.as_ref().is_some_and(|names| !names.is_empty()),
                "case {:?}: expected the engine to publish the settings of its own settings \
                 structure, got {published:?}",
                engine.engine_name
            );
        }
    }

    #[test]
    fn an_attribute_naming_a_setting_the_engine_publishes_is_accepted() {
        // One row per form the rule generalises over: the spelling the settings report
        // carries, the lower-camel spelling the member docs write as an attribute, several
        // attributes in one bag, a bag with a trailing semicolon, a value carrying its own
        // equal sign, and the engines of each settings family.
        let cases: &[(&str, &str)] = &[
            ("mysql", "AfterConnectScript=SET time_zone='UTC'"),
            ("mysql", "eventsPollInterval=5;"),
            ("mariadb", "serverTimezone=US/Pacific;maxFileSize=512"),
            ("aurora", "parallelLoadThreads=2"),
            ("gcp-mysql", "afterConnectScript=SELECT 1"),
            ("postgres", "pluginName=pglogical;slotName=dms"),
            ("aurora-postgresql", "heartbeatEnable=true"),
            ("oracle", "addSupplementalLogging=Y"),
            ("sqlserver", "safeguardPolicy=RELY_ON_SQL_SERVER_REPLICATION_AGENT"),
            ("sybase", "secretsManagerSecretId=sybase-secret"),
            ("db2", "maxKBytesPerRead=64"),
            ("mongodb", "authMechanism=scram-sha-1;nestingLevel=one"),
            ("docdb", "docsToInvestigate=1000"),
            ("documentdb", "extractDocId=true"),
            ("s3", "bucketFolder=cdc;csvDelimiter=|"),
            ("dynamodb", "serviceAccessRoleArn=arn:aws:iam::000000000000:role/dms"),
            ("kinesis", "messageFormat=json"),
            ("kafka", "topic=dms;includeControlDetails=true"),
            ("elasticsearch", "errorRetryDuration=300"),
            ("opensearch", "fullLoadErrorPercentage=10"),
            ("neptune", "maxRetryCount=5"),
            ("redshift", "acceptAnyDate=true;dateFormat=auto"),
            ("redis", "sslSecurityProtocol=ssl-encryption"),
            ("timestream", "magneticDuration=7"),
            ("dms-transfer", "bucketName=transfer"),
        ];
        for (engine_name, attributes) in cases {
            let refused = refusal(engine_name, attributes);
            assert!(
                refused.is_none(),
                "case {engine_name:?}/{attributes:?}: expected the bag to be accepted, got \
                 {refused:?}"
            );
        }
    }

    #[test]
    fn an_attribute_the_engine_publishes_no_setting_under_is_refused() {
        // Each row is a name no settings structure of that engine has: a name of no engine
        // at all, a name another engine publishes but this one does not, and an entry
        // carrying no equal sign.
        let cases: &[(&str, &str, &str)] = &[
            ("mysql", "noSuchSettingName=1", "noSuchSettingName"),
            (
                "mysql",
                "afterConnectScript=SELECT 1;noSuchSettingName=1",
                "noSuchSettingName",
            ),
            // `BucketFolder` is an S3 setting; a MySQL endpoint publishes none.
            ("mysql", "bucketFolder=cdc", "bucketFolder"),
            // `PluginName` is a PostgreSQL setting; an Oracle endpoint publishes none.
            ("oracle", "pluginName=pglogical", "pluginName"),
            // `AddSupplementalLogging` is an Oracle setting, not a Redis one.
            ("redis", "addSupplementalLogging=Y", "addSupplementalLogging"),
            ("s3", "serverTimezone=UTC", "serverTimezone"),
            // An entry carrying no equal sign names the attribute and nothing else.
            ("postgres", "noSuchSettingName", "noSuchSettingName"),
        ];
        for (engine_name, attributes, offending) in cases {
            let refused = refusal(engine_name, attributes);
            assert_eq!(
                refused.as_deref(),
                Some(unsupported_connection_attribute_message(offending).as_str()),
                "case {engine_name:?}/{attributes:?}: expected the unsupported-value sentence \
                 naming {offending:?}, got {refused:?}"
            );
        }
    }

    #[test]
    fn an_engine_the_service_runs_no_endpoint_for_grounds_no_refusal() {
        for engine_name in ["sqlite", "", "MYSQL-UNKNOWN"] {
            let refused = refusal(engine_name, "noSuchSettingName=1");
            assert!(
                refused.is_none(),
                "case {engine_name:?}: expected no refusal for an engine that publishes no \
                 settings, got {refused:?}"
            );
            assert!(
                endpoint_setting_names(engine_name).is_none(),
                "case {engine_name:?}: expected no published settings at all"
            );
        }
    }

    #[test]
    fn a_bag_that_names_no_attribute_carries_nothing_to_refuse() {
        for attributes in ["", ";", " ; "] {
            assert_eq!(
                connection_attribute_names(attributes).count(),
                0,
                "case {attributes:?}: expected the bag to name no attribute"
            );
            let refused = refusal("mysql", attributes);
            assert!(
                refused.is_none(),
                "case {attributes:?}: expected an empty bag to be accepted, got {refused:?}"
            );
        }
    }
}
