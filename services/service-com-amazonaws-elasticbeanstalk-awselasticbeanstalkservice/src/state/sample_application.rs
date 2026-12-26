// SPDX-License-Identifier: CC0-1.0

//! The SAMPLE APPLICATION an environment deploys when the deployment names no source of its
//! own.
//!
//! ## The rule this module implements
//!
//! Two members document the same default in this service's model. `CreateEnvironment`'s
//! `VersionLabel` is "the name of the application version to deploy", with "Default: If not
//! specified, Elastic Beanstalk attempts to deploy the sample application", and
//! `CreateApplicationVersion`'s `SourceBundle` says "If neither `SourceBundle` nor
//! `SourceBuildInformation` are provided, Elastic Beanstalk uses a sample application". So a
//! deployment that carries no client source is not a deployment of NOTHING: the platform
//! deploys the sample application, the instances run it, and the address the environment
//! publishes is answered by it — the environment reports itself `Ready` and healthy, and a
//! client that dials it reaches an application rather than a proxy with no upstream.
//!
//! ## What is REAL here
//!
//! The sample application is the SERVICE's own, the way the platform catalog and the
//! configuration-option catalog are: the files below are its source, and an environment that
//! deploys it runs them through the very engine a client's own bundle is run by
//! ([`super::application_runtime`] for the JavaScript platforms,
//! [`super::python_application`] for the Python ones) — nothing here answers a request itself.
//! The bundle carries an entry point for each platform language this emulator embeds an engine
//! for, so whichever platform an environment runs, the sample application it deploys is one
//! that platform starts; AWS ships a bundle per platform, and one bundle carrying both entry
//! points is this emulator's way of saying the same thing once
//! ([`super::application_entry`] picks per platform).

use super::*;

/// The version label Elastic Beanstalk gives the sample application — the label a client reads
/// on a version it did not create itself, and the one a deployment that names no version at all
/// is reported under.
pub const SAMPLE_APPLICATION_VERSION_LABEL: &str = "Sample Application";

/// The page the sample application answers with. Elastic Beanstalk's own sample application
/// serves a congratulations page naming the service; the WORDING is this emulator's, since
/// neither the model nor the API reference states the body of that page — what the model does
/// state is that the application is deployed and therefore answers.
const SAMPLE_PAGE: &str = "<html><head><title>AWS Elastic Beanstalk</title></head><body>\
<h1>Congratulations</h1><p>Your AWS Elastic Beanstalk application is now running on your own \
dedicated environment in the AWS Cloud.</p></body></html>";

/// The manifest a Node.js platform reads the sample application's entry point out of.
const SAMPLE_PACKAGE_JSON: &str = r#"{"name":"elastic-beanstalk-sample-application","version":"1.0.0","main":"app.js","scripts":{"start":"node app.js"}}"#;

/// The file name a Node.js platform starts the sample application from, and its source: a server
/// that answers every path with the page above.
const SAMPLE_APP_JS_NAME: &str = "app.js";

/// The file name a Python platform starts the sample application from (the module
/// `aws:elasticbeanstalk:container:python` / `WSGIPath` names by default), and its source: the
/// WSGI application that answers every path with the same page.
const SAMPLE_APPLICATION_PY_NAME: &str = "application.py";

/// The JavaScript source of the sample application.
fn sample_app_js() -> String {
    format!(
        "var http = require('http');\n\
         var port = process.env.PORT || 8080;\n\
         var page = {SAMPLE_PAGE:?};\n\
         http.createServer(function (request, response) {{\n\
         \x20 response.writeHead(200, {{ 'Content-Type': 'text/html' }});\n\
         \x20 response.end(page);\n\
         }}).listen(port);\n\
         console.log('The sample application is listening on port ' + port);\n"
    )
}

/// The Python source of the sample application.
fn sample_application_py() -> String {
    format!(
        "PAGE = {SAMPLE_PAGE:?}\n\n\n\
         def application(environ, start_response):\n\
         \x20   body = PAGE.encode('utf-8')\n\
         \x20   start_response('200 OK', [('Content-Type', 'text/html'),\n\
         \x20                             ('Content-Length', str(len(body)))])\n\
         \x20   return [body]\n"
    )
}

/// The source bundle of the sample application: the files an environment that deploys it runs.
///
/// Built here rather than read out of object storage, because this archive is not a client's:
/// `CreateApplicationVersion` records the sample application's own S3 location for a version
/// created with no source ([`sample_application_source_bundle`]), which is an AWS-owned object
/// no caller of this emulator put there.
#[must_use]
pub fn sample_application_bundle() -> ApplicationBundle {
    let mut files: ::std::collections::BTreeMap<String, Vec<u8>> =
        ::std::collections::BTreeMap::new();
    files.insert(
        "package.json".to_string(),
        SAMPLE_PACKAGE_JSON.as_bytes().to_vec(),
    );
    files.insert(SAMPLE_APP_JS_NAME.to_string(), sample_app_js().into_bytes());
    files.insert(
        SAMPLE_APPLICATION_PY_NAME.to_string(),
        sample_application_py().into_bytes(),
    );
    ApplicationBundle { files }
}

impl ApplicationVersion {
    /// Whether this version IS the sample application: its create named neither a source bundle
    /// of its own nor a commit to build from, so the location it reports is the sample
    /// application's and the files it deploys are the sample's
    /// ([`sample_application_bundle`]).
    ///
    /// FALSE for every version whose source a client named — including one whose archive this
    /// service could not read, which is that client's archive and not the sample.
    #[must_use]
    pub fn deploys_the_sample_application(&self) -> bool {
        if self.bundle.is_some() || self.undeployable_bundle {
            return false;
        }
        let Some(location) = self.source_bundle.as_ref() else {
            return false;
        };
        let key_is_the_samples = location.s3_key.as_deref() == Some(SAMPLE_APPLICATION_S3_KEY);
        let bucket_is_elastic_beanstalks = location
            .s3_bucket
            .as_deref()
            .is_some_and(|bucket| bucket.starts_with(SAMPLE_APPLICATION_S3_BUCKET_PREFIX));
        key_is_the_samples && bucket_is_elastic_beanstalks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One stored version, for the rows below.
    fn version(source_bundle: Option<S3Location>, bundle: Option<ApplicationBundle>) -> ApplicationVersion {
        ApplicationVersion {
            application_name: "an-application".to_string(),
            version_label: "a-version".to_string(),
            arn: String::new(),
            description: None,
            source_bundle,
            bundle,
            undeployable_bundle: false,
            process: None,
            status: VERSION_STATUS_UNPROCESSED.to_string(),
            date_created: now(),
            date_updated: now(),
            tags: Vec::new(),
            sequence: 1,
            pending_processing: None,
        }
    }

    /// RULE: the sample application's bundle carries an entry point for every platform language
    /// this emulator embeds an engine for, so whichever platform an environment runs, the sample
    /// it deploys is one that platform STARTS.
    #[test]
    fn the_sample_bundle_is_started_by_every_platform_this_emulator_runs() {
        // The rows span the platform categories the catalog publishes an engine for, plus a
        // deployment whose platform states none.
        let cases: &[(&str, Option<&str>)] = &[
            ("a Node.js platform", Some(PLATFORM_CATEGORY_NODEJS)),
            ("a Python platform", Some(PLATFORM_CATEGORY_PYTHON)),
            ("a platform stating no category", None),
        ];
        let bundle = sample_application_bundle();
        for (case, platform_category) in cases {
            let entry = application_entry(&bundle, *platform_category, &[]);
            assert!(
                entry.is_some(),
                "case {case:?}: expected the sample application to have an entry point, got \
                 {entry:?}"
            );
        }
    }

    /// RULE: a version whose create named neither a source bundle nor a commit IS the sample
    /// application; one whose source a client named is that client's, whatever this service
    /// could read of it.
    #[test]
    fn only_a_version_with_no_source_of_its_own_is_the_sample_application() {
        let clients_bundle = S3Location {
            s3_bucket: Some("a-clients-bucket".to_string()),
            s3_key: Some("an-application/bundle.zip".to_string()),
        };
        // The rows span where a version's source came from, and whether its archive was read.
        let cases: Vec<(&str, ApplicationVersion, bool)> = vec![
            (
                "a version created with no source at all",
                version(Some(sample_application_source_bundle("us-east-1")), None),
                true,
            ),
            (
                "the same version in another Region",
                version(Some(sample_application_source_bundle("eu-west-2")), None),
                true,
            ),
            (
                "a version whose client bundle was read",
                version(Some(clients_bundle.clone()), Some(sample_application_bundle())),
                false,
            ),
            (
                "a version whose client bundle was not read",
                version(Some(clients_bundle), None),
                false,
            ),
            ("a version reporting no source location", version(None, None), false),
        ];
        for (case, version, expected) in cases {
            let actual = version.deploys_the_sample_application();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected deploys_the_sample_application to be {expected}, got \
                 {actual}"
            );
        }
    }
}
