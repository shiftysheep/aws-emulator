// SPDX-License-Identifier: CC0-1.0

//! What the `description` of an AWS MANAGED security requirement says, over the wire.
//!
//! RULE under test: the requirements of a pack whose `managementType` is `AWS_MANAGED` are
//! service-published catalog content, identical in every account and region and derived
//! from nothing in the request, so each `description` is a FIXED string the emulator
//! reproduces as the pack publishes it — the statement's own words, in the voice its pack
//! publishes statements in — rather than a restatement of what the requirement is about.
//!
//! Three kinds of case, all driven through the real router (`crate::support`):
//!
//! * the statements whose published wording is on record are asserted WHOLE, byte for
//!   byte, through both readers of a stored requirement and on two independent boots;
//! * the obligations the record quotes out of the middle or the end of a
//!   statement — its enumerations, its parenthetical examples, its framework vocabulary —
//!   are asserted to appear in it word for word;
//! * every other statement of those packs is asserted to carry its pack's published form,
//!   so a statement swapped for prose of another voice, or abridged below the shortest
//!   statement its own pack is recorded publishing, fails here even though no recording
//!   quotes it.
//!
//! The base pack is a row of its own in the last case: its rules are published as single
//! statements in a different voice, so the form asserted is per pack rather than a blanket
//! shape every managed requirement is bent into.

use serde_json::{json, Value};
use service_com_amazonaws_securityagent_securityagent::state::MAX_PAGE_SIZE;
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{emulator, member, ok};

/// Every summary `ListSecurityRequirements` reports for `pack_id`, paged to the end.
async fn list_all(router: &MultiServiceRouter, pack_id: &str, case: &str) -> Vec<Value> {
    let mut summaries = Vec::new();
    let mut token: Option<String> = None;
    // One more round than there can be pages of a single entry each, so a cursor that
    // never retires fails the case instead of hanging it.
    for _ in 0..(MAX_PAGE_SIZE as usize + 2) {
        let mut request = json!({"packId": pack_id});
        if let Some(token) = &token {
            request["nextToken"] = json!(token);
        }
        let payload = ok(router, "ListSecurityRequirements", &request, case).await;
        let page = payload
            .get("securityRequirementSummaries")
            .and_then(Value::as_array)
            .unwrap_or_else(|| {
                panic!("case {case:?}: no securityRequirementSummaries list: {payload}")
            })
            .clone();
        summaries.extend(page);
        match member(&payload, "nextToken") {
            Some(next) => token = Some(next),
            None => return summaries,
        }
    }
    panic!("case {case:?}: ListSecurityRequirements never stopped handing out cursors");
}

/// The record `BatchGetSecurityRequirements` reports for one name inside `pack_id`.
async fn batch_get_one(
    router: &MultiServiceRouter,
    pack_id: &str,
    name: &str,
    case: &str,
) -> Value {
    let payload = ok(
        router,
        "BatchGetSecurityRequirements",
        &json!({"packId": pack_id, "securityRequirementNames": [name]}),
        case,
    )
    .await;
    payload
        .get("securityRequirements")
        .and_then(Value::as_array)
        .and_then(|records| records.first())
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the batch read reported no record: {payload}"))
}

/// The published `description` of the managed requirements whose recorded wording is known,
/// written out WHOLE so that a re-worded statement fails a case instead of moving both
/// sides of the comparison at once.
///
/// Source: the recorded `description` of each of these requirements on its own step of the
/// `securityagent-catalog-list-security-requirements` fixture (steps `task#2`, `task#3` and
/// `task#4`), quoted in the reports that filed the paraphrases. Each string is wholly FIXED
/// catalog content: it carries no account id, region, generated id, limit or timestamp from
/// the request or from state, so the statement IS the requirement and not one run's value.
/// The rows differ along the pack the statement belongs to, which is what the voice of the
/// statement varies with, and along the subject the statement is written about — the
/// workload, its components, its accounts or its architecture document.
const RECORDED_STATEMENTS: [(&str, &str, &str); 25] = [
    (
        "srp-am-nist-csf",
        "continuous-workload-cybersecurity-risk-management",
        "Workload security posture should be treated as a living, continuously evolving \
         state rather than a fixed point-in-time assessment. The workload architecture is \
         expected to reflect an ongoing understanding of its current security posture, a \
         defined target state, and a documented path for closing identified gaps. This \
         approach acknowledges that the workload's threat landscape, dependencies, and \
         risk tolerance may shift over time due to changes in functionality, \
         infrastructure, regulatory requirements, or organizational priorities. Continuous \
         risk management enables the workload to maintain mission-essential functions \
         while adapting security controls to emerging risks and opportunities.",
    ),
    (
        "srp-am-pci-dss",
        "automated-audit-log-review-and-anomaly-detection",
        "The workload should implement automated mechanisms for continuous review of audit \
         logs to identify anomalies, exceptions, and suspicious activity. Logs from \
         components that store, process, or transmit sensitive data (such as cardholder \
         data), components performing security functions (e.g., network controls, \
         IDS/IPS, authentication), and all critical system components should be reviewed \
         at least daily through automated means. Exceptions and anomalies identified \
         during log review should be triaged, prioritized, and escalated through a defined \
         process to reduce the window of exposure from potential breaches.",
    ),
    (
        "srp-am-well-architected",
        "automated-remediation-with-oversight-architecture",
        "Architecture documents must define how the workload automatically enforces \
         configuration requirements and corrects policy violations with appropriate \
         oversight mechanisms. The design must specify which configuration or policy \
         violations can be automatically corrected versus those requiring human judgment. \
         The architecture must demonstrate automated enforcement mechanisms that detect \
         and remediate drift from desired state, such as restoring required \
         configurations, removing unauthorized changes, or enforcing security policies. \
         The design must include oversight controls to ensure automated corrections are \
         appropriate, including validation before execution, monitoring of correction \
         outcomes, and safeguards against unintended impacts. The architecture must show \
         how automated enforcement reduces response time to violations while maintaining \
         control over potentially disruptive changes.",
    ),
    (
        "srp-am-nist-csf",
        "adverse-event-analysis-and-threat-intelligence-integration",
        "Workloads should be designed to support the detection and analysis of anomalies, \
         indicators of compromise (IoCs), and other potentially adverse events. This \
         includes emitting sufficient telemetry from all workload components to enable \
         multi-source correlation, integrating cyber threat intelligence (CTI) to \
         contextualize observed anomalies against known tactics, techniques, and \
         procedures (TTPs), and establishing defined criteria for escalating adverse \
         events to formal incident declarations. The design should ensure that adverse \
         event information flows to authorized personnel and automated response tooling \
         in a timely manner, enabling accurate impact and scope estimation.",
    ),
    (
        "srp-am-pci-dss",
        "account-data-classification-and-retention-controls",
        "Workloads that store, process, or transmit payment account data should clearly \
         identify and classify cardholder data (CHD) elements—including PAN, cardholder \
         name, expiration date, and service code—and sensitive authentication data (SAD) \
         elements—including full track data, card verification codes, and PINs/PIN \
         blocks. The architecture should enforce that SAD is never retained after \
         transaction authorization, even in encrypted form. PAN, if stored \
         post-authorization, should be rendered unreadable through cryptographic means or \
         equivalent protection. Third-party services handling account data on behalf of \
         the workload should be subject to documented accountability for data protection.",
    ),
    (
        "srp-am-well-architected",
        "authenticated-network-communication-architecture",
        "Architecture documents must define how network communications are authenticated \
         to verify the identity of communicating parties. The design must specify \
         authentication mechanisms for service-to-service communications (east-west \
         traffic) and external communications (north-south traffic), rejecting the \
         principle that network boundaries alone provide sufficient trust. The \
         architecture must demonstrate authentication through cryptographic protocols \
         (TLS with certificate validation, mutual TLS, IPsec) or identity-based \
         authentication mechanisms (AWS SigV4, IAM role-based authentication). The design \
         must show that services verify caller identity before allowing communications, \
         even when services are within the same network boundary.",
    ),
    (
        "srp-am-nist-csf",
        "ai-component-risk-assessment-and-security-integration",
        "Workloads that incorporate AI or machine learning components — such as inference \
         endpoints, LLM integrations, ML training pipelines, or AI-assisted decision \
         systems — should proactively identify and address the unique security and \
         privacy risks those components introduce. AI systems can expand a workload's \
         attack surface through adversarial input manipulation, data poisoning of training \
         or fine-tuning datasets, model inversion attacks, and large-scale privacy \
         exposure from data processing. Security risk assessment for AI components is \
         recommended to be integrated with the workload's broader threat model and risk \
         management approach, covering the full AI lifecycle from design through \
         deployment and ongoing evaluation.",
    ),
    (
        "srp-am-pci-dss",
        "anti-malware-protection-for-workload-components",
        "Workload system components should be protected against malicious software \
         through deployment of anti-malware capabilities that detect, block, or contain \
         known malware types. The solution should provide real-time or continuous \
         protection, maintain current threat definitions via automatic updates, and \
         generate audit logs. Components assessed as not susceptible to malware (e.g., \
         certain serverless functions or hardened containers) should be documented with \
         periodic re-evaluation of that determination.",
    ),
    (
        "srp-am-well-architected",
        "automated-certificate-management-architecture",
        "Architecture documents must define a certificate management strategy for \
         securing data in transit using Transport Layer Security (TLS) with automated \
         provisioning, deployment, and renewal to prevent certificate expiration \
         incidents. The design must specify how certificates are obtained, deployed to \
         services, and automatically renewed before expiration. The architecture must \
         demonstrate integration with certificate management services or automation \
         mechanisms that eliminate manual certificate lifecycle management. The design \
         must show how automated renewal prevents service disruptions from expired \
         certificates and reduces operational overhead of manual certificate tracking and \
         replacement.",
    ),
    (
        "srp-am-nist-csf",
        "compliance-driven-workload-security-design",
        "Workload architectures should reflect a clear understanding of the legal, \
         regulatory, and contractual cybersecurity obligations applicable to the data they \
         process and the services they provide. Applicable compliance regimes (such as \
         HIPAA, PCI DSS, GDPR, FISMA, or sector-specific regulations) impose minimum \
         security standards — including data protection, access control, audit logging, and \
         breach notification — that should be translated into concrete architectural \
         decisions. Contractual obligations from customers or supply chain partners may \
         impose additional requirements beyond legal minimums and should similarly be \
         incorporated into the workload's security design. Stakeholder and service \
         dependencies should be understood so that compliance scope, impact boundaries, and \
         recovery priorities are accurately reflected in the architecture.",
    ),
    (
        "srp-am-pci-dss",
        "anti-phishing-controls-for-workload-communications",
        "The workload should implement technical and automated mechanisms to detect and \
         protect against phishing attacks targeting personnel who access in-scope system \
         components. This includes anti-spoofing controls for workload-owned domains and \
         automated filtering or inspection of inbound communications. A combination of \
         approaches is recommended to reduce reliance on human judgment for identifying \
         malicious communications.",
    ),
    (
        "srp-am-pci-dss",
        "application-and-system-account-security-management",
        "Application and system accounts should be strictly managed to ensure they are used \
         only for their intended purpose and are not susceptible to misuse. These accounts \
         pose elevated security risk due to their privileged access (e.g., programmatic \
         database access) and should be designed to prevent interactive login where \
         possible, avoid hard-coded credentials, and protect authentication factors against \
         compromise through rotation and complexity requirements.",
    ),
    (
        "srp-am-well-architected",
        "automated-credential-governance-architecture",
        "Architecture documents must define how credentials used by the workload are \
         managed, rotated, and monitored throughout their lifecycle. The design must specify \
         automated mechanisms for rotating long-term credentials (database passwords, API \
         keys, service account credentials, access keys) to limit credential lifespan and \
         reduce exposure risk. The architecture must demonstrate monitoring for credential \
         misuse or anomalous usage patterns. For credentials that cannot be eliminated in \
         favor of temporary credentials (IAM roles), the design must specify rotation \
         schedules, automation approaches, and secure storage mechanisms. The architecture \
         must show how unused or obsolete credentials are identified and removed to maintain \
         least privilege.",
    ),
    (
        "srp-am-nist-csf",
        "comprehensive-logging-and-continuous-monitoring-coverage",
        "Workloads should generate structured log records across all relevant components \
         — including application logic, network traffic, runtime environments, and \
         integrations with external service providers — and make those logs continuously \
         available to monitoring and detection systems. Without deliberate design of \
         logging coverage and monitoring pipelines, the workload creates blind spots that \
         delay or prevent detection of attacks, compromises, and anomalous behavior. The \
         architecture should establish persistent visibility into the workload's \
         environment, enabling timely discovery of indicators of compromise and adverse \
         events that support effective incident response.",
    ),
    (
        "srp-am-pci-dss",
        "audit-log-protection-integrity-and-retention",
        "Audit logs generated by the workload should be protected from unauthorized \
         access, modification, and destruction to ensure their integrity and availability \
         for security investigations. Logs should be centralized to tamper-resistant \
         storage, monitored for integrity changes, and retained for a minimum of 12 months \
         with at least three months immediately accessible for analysis. This ensures that \
         even if a workload component is compromised, the audit trail remains intact and \
         useful for forensic investigation.",
    ),
    (
        "srp-am-well-architected",
        "automated-data-classification-architecture",
        "Architecture documents must define how data processed or stored by the workload \
         is classified to determine appropriate protection controls. The design must \
         specify the data classification approach used to identify sensitive data types \
         (PII, PHI, financial data, confidential business data) and distinguish them from \
         non-sensitive data. The architecture must demonstrate how data classification is \
         performed, whether through automated scanning, manual tagging, or hybrid \
         approaches. The design must show how classification results drive protection \
         decisions, ensuring sensitive data receives appropriate controls (encryption, \
         access restrictions, logging, retention policies) based on its sensitivity \
         level.",
    ),
    (
        "srp-am-nist-csf",
        "forensic-readiness-and-evidence-integrity-for-workloads",
        "Workloads should be designed to support forensic investigation by producing \
         comprehensive, tamper-evident audit trails and operational telemetry. This \
         includes capturing sufficient event data (actions, actors, timestamps, and \
         context) to enable root cause analysis, preserving the integrity and provenance \
         of that data so findings are reliable and legally admissible, and generating \
         enough telemetry to estimate the magnitude and scope of an incident. Evidence \
         integrity techniques — such as write-once or append-only log storage, \
         cryptographic hashing, and chain-of-custody controls — are recommended to ensure \
         investigation records cannot be altered after the fact.",
    ),
    (
        "srp-am-pci-dss",
        "cardholder-data-encryption-scope-isolation",
        "Workloads that handle cardholder data should architect encryption and key \
         management such that encrypted cardholder data is isolated from decryption keys \
         and key management processes. Encryption alone is insufficient to remove \
         cardholder data from PCI DSS scope; the design should ensure that systems storing \
         encrypted cardholder data do not co-reside with or have access to decryption \
         keys. Where third-party service providers are involved, responsibilities for \
         encryption, key management, and applicable security controls should be clearly \
         defined and documented.",
    ),
    (
        "srp-am-nist-csf",
        "holistic-cybersecurity-coverage-across-all-risk-functions",
        "A workload's security architecture is expected to address cybersecurity risk \
         management holistically, spanning all major functional domains: governance, asset \
         identification, protection, detection, response, and recovery. These functions \
         are not sequential phases but concurrent, continuous concerns — preventive and \
         preparatory controls (govern, identify, protect) should operate continuously \
         alongside detection capabilities, while response and recovery capabilities should \
         be designed and ready before incidents occur. Treating security as a \
         single-dimension concern (e.g., only perimeter protection) leaves critical gaps \
         in the workload's overall risk posture.",
    ),
    (
        "srp-am-pci-dss",
        "cde-network-segmentation-and-scope-minimization",
        "Workloads that store, process, or transmit cardholder data (CHD) or sensitive \
         authentication data (SAD) should implement network segmentation to isolate the \
         cardholder data environment (CDE) from other system components. The architecture \
         should clearly identify all locations and flows of account data, minimize the \
         number of components with access to CHD/SAD, and ensure that out-of-scope \
         components cannot impact the security of cardholder data even if compromised.",
    ),
    (
        "srp-am-well-architected",
        "automated-security-testing-architecture",
        "Architecture documents must define how security requirements are validated and \
         verified before deployment to production. The design must specify the validation \
         approach used to confirm security controls are correctly implemented and \
         functioning as intended. The architecture must demonstrate testing or \
         verification mechanisms that identify security issues before release, whether \
         through automated testing, security reviews, compliance validation, or other \
         verification methods. The design must show how validation is integrated into the \
         development or deployment process to provide early detection of security issues, \
         reducing the risk of deploying systems with security vulnerabilities or \
         misconfigurations.",
    ),
    (
        "srp-am-nist-csf",
        "incident-response-recovery-communication-planning",
        "Workloads should incorporate a structured communication strategy as part of their \
         incident response and recovery design. This includes pre-identifying internal and \
         external stakeholders (such as customers, regulators, partners, and supply chain \
         contacts), defining notification timelines and escalation paths, and establishing \
         approved channels and messaging templates for both incident response and recovery \
         updates. Timely, accurate communication during and after an incident is critical \
         to meeting legal breach-notification obligations, enabling coordinated response, \
         and preserving stakeholder trust. Failure to plan communication pathways in \
         advance can result in delayed notifications, regulatory penalties, and \
         reputational harm.",
    ),
    (
        "srp-am-pci-dss",
        "cde-network-segmentation-and-traffic-control",
        "The workload architecture should enforce strict network segmentation around the \
         cardholder data environment (CDE), implementing deny-by-default traffic controls \
         for both inbound and outbound flows. Network security controls (such as \
         firewalls, security groups, network ACLs, or equivalent mechanisms) should ensure \
         that only explicitly authorized and necessary traffic is permitted to and from \
         components that process or store cardholder data. Systems storing cardholder data \
         should not be directly accessible from untrusted networks, and anti-spoofing \
         measures should be in place to prevent forged source addresses from reaching \
         trusted network segments.",
    ),
    (
        "srp-am-well-architected",
        "automated-threat-intelligence-integration",
        "Architecture documents must specify how threat intelligence and security updates \
         will be integrated into the workload's security posture through automated \
         mechanisms. The design must identify threat intelligence sources and automated \
         services that provide continuous updates on emerging threats, vulnerabilities, \
         and attack patterns. The architecture must demonstrate how threat intelligence \
         informs the workload's detection, prevention, and response capabilities. The \
         design must show preference for automated threat intelligence integration that \
         stays current with evolving threats without requiring manual threat feed \
         management or constant manual updates.",
    ),
    (
        "srp-am-nist-csf",
        "least-privilege-and-separation-of-duties-for-workload-access",
        "Workload access permissions, entitlements, and authorizations should be designed \
         and enforced according to the principles of least privilege and separation of \
         duties. Each user, service identity, and component should be granted only the \
         minimum permissions necessary to perform its authorized function — no more. \
         Sensitive or high-impact operations (such as data deletion, privilege escalation, \
         or production deployments) should require involvement from more than one role or \
         identity, preventing any single actor from completing a critical action \
         unilaterally. Access permissions should also be reviewed periodically to ensure \
         they remain appropriate as the workload evolves, roles change, and team members \
         transition.",
    ),
];

/// RULE: a managed requirement's `description` is the statement its pack publishes, word
/// for word — the whole string is the content, so a shortened, re-voiced or extended
/// restatement of it is different content and not a different rendering of the same
/// content.
///
/// The rows are every statement whose published wording is on record, crossed with the two
/// readers that project a stored requirement (the listing and the batch read) and with two
/// independent boots, because catalog content varies with neither the reader nor the run.
#[tokio::test]
async fn a_recorded_managed_statement_is_reproduced_word_for_word() {
    for boot in 0..2 {
        let router = emulator();

        for (pack_id, name, statement) in RECORDED_STATEMENTS {
            let case = format!("boot {boot} {pack_id} / {name}");
            let summaries = list_all(&router, pack_id, &case).await;
            let summary = summaries
                .iter()
                .find(|summary| member(summary, "name").as_deref() == Some(name))
                .unwrap_or_else(|| panic!("case {case:?}: the listing does not report it"));
            let record = batch_get_one(&router, pack_id, name, &case).await;

            for (reader, payload) in [("the listing", summary), ("the batch read", &record)] {
                assert_eq!(
                    member(payload, "description").as_deref(),
                    Some(statement),
                    "case {case:?} through {reader}: expected the published statement \
                     {statement:?}, got {:?}",
                    member(payload, "description")
                );
            }
        }
    }
}

/// The form a pack publishes its requirement statements in: the openings a statement of that
/// pack carries, any one of them (empty where the pack's recorded statements open on several
/// different subjects), the phrases each one states — matched in lower case, so the position
/// of a phrase in a sentence does not decide the case — and whether the statement is a single
/// sentence.
///
/// Source: the recorded statements in [`RECORDED_STATEMENTS`] for the three framework
/// packs — the workload-design
/// voice of the NIST CSF pack ("Workloads should be designed to ...", "Workloads that
/// ... should ...", "Workload architectures should ...", "A workload's security architecture
/// is expected to ..."), the should-statement voice of the
/// PCI DSS pack, whose subject is the workload, its components or its accounts ("Workloads
/// that store, process, or transmit payment account data should ...", "Workload system
/// components should ...", "The workload should ...", "Application and system accounts
/// should ...") and the
/// architecture-document voice of the Well-Architected pack ("Architecture documents must
/// define ... The design must ...") — and, for the base pack, the statements recorded on
/// step `task#1` of the same fixture ("Ensure the system supports security monitoring."),
/// which are published as one sentence in a voice of their own.
const PUBLISHED_STATEMENT_FORM: [(&str, &[&str], &[&str], bool); 4] = [
    ("srp-am-base", &[], &[], true),
    (
        "srp-am-nist-csf",
        &["Workload", "A workload"],
        &["workload", " should "],
        false,
    ),
    ("srp-am-pci-dss", &[], &[" should "], false),
    (
        "srp-am-well-architected",
        &[
            "Architecture documents must define ",
            "Architecture documents must specify ",
        ],
        &["the design must "],
        false,
    ),
];

/// How many sentences a statement is written in: the full stops that END one, which is a
/// full stop at the end of the text or one followed by a space and a capital letter. A full
/// stop inside an abbreviation or a version (`e.g. `, `v4.0.1 `) is followed by a lower
/// case letter or a digit, so it does not end a sentence.
fn sentences(statement: &str) -> usize {
    statement
        .match_indices('.')
        .filter(|(at, _)| {
            let mut rest = statement[at + 1..].chars();
            match rest.next() {
                None => true,
                Some(' ') => rest.next().is_some_and(char::is_uppercase),
                Some(_) => false,
            }
        })
        .count()
}

/// The shortest statement a pack is RECORDED publishing: the fewest sentences and the
/// fewest characters any [`RECORDED_STATEMENTS`] entry of that pack is written in.
///
/// A statement shorter than that is an abridgement of the pack's published prose rather
/// than a statement of it, so this is the floor every statement of the pack has to clear —
/// derived from the record instead of chosen, and it rises on its own as more of the
/// catalog's wording is recorded.
fn recorded_floor(pack_id: &str) -> (usize, usize) {
    RECORDED_STATEMENTS
        .iter()
        .filter(|(pack, _, _)| *pack == pack_id)
        .fold(
            (usize::MAX, usize::MAX),
            |(fewest_sentences, fewest_bytes), (_, _, statement)| {
                (
                    fewest_sentences.min(sentences(statement)),
                    fewest_bytes.min(statement.len()),
                )
            },
        )
}

/// RULE: the statements of one managed pack are published in ONE voice — the voice its
/// recorded statements are published in — so every requirement of the pack carries that
/// pack's form, not only the ones a recording quotes.
///
/// The rows are the four packs the catalog advertises crossed with every requirement each
/// one ships, so a statement rewritten in another pack's voice, or in prose of none, fails
/// here whichever pack and whichever name it is. The base pack is included to pin that the
/// form is per pack: its statements must stay single statements and must NOT take the
/// framework packs' workload-design voice.
#[tokio::test]
async fn every_managed_statement_carries_its_packs_published_form() {
    let router = emulator();

    for (pack_id, openings, phrases, single_statement) in PUBLISHED_STATEMENT_FORM {
        let listed = list_all(&router, pack_id, pack_id).await;
        assert!(
            !listed.is_empty(),
            "case {pack_id:?}: the pack reported no requirements at all"
        );

        for summary in &listed {
            let name = member(summary, "name")
                .unwrap_or_else(|| panic!("case {pack_id:?}: a summary carries no name"));
            let case = format!("{pack_id} / {name}");
            let description = member(summary, "description")
                .unwrap_or_else(|| panic!("case {case:?}: no description was reported"));
            let count = sentences(&description);

            assert!(
                description.trim() == description && description.ends_with('.'),
                "case {case:?}: expected a trimmed, terminated statement, got {description:?}"
            );

            if single_statement {
                assert_eq!(
                    count, 1,
                    "case {case:?}: expected the rule's single published statement, got \
                     {count} sentences: {description:?}"
                );
                assert!(
                    !description.starts_with("Workloads ")
                        && !description.starts_with("Architecture documents "),
                    "case {case:?}: this pack publishes its rules in its own voice, not a \
                     framework pack's: {description:?}"
                );
                continue;
            }

            let (fewest_sentences, fewest_bytes) = recorded_floor(pack_id);
            assert!(
                count >= fewest_sentences && description.len() >= fewest_bytes,
                "case {case:?}: expected the requirement's published prose — what the \
                 workload must do, the specifics it enumerates and what its absence costs \
                 — at least the {fewest_sentences} sentence(s) and {fewest_bytes} \
                 characters of the shortest statement this pack is recorded publishing, \
                 got {count} sentence(s) of {} characters: {description:?}",
                description.len()
            );
            assert!(
                openings.is_empty()
                    || openings
                        .iter()
                        .any(|opening| description.starts_with(opening)),
                "case {case:?}: this pack publishes its statements opening on one of \
                 {openings:?}, got {description:?}"
            );
            let lowered = description.to_lowercase();
            for phrase in phrases {
                assert!(
                    lowered.contains(phrase),
                    "case {case:?}: this pack's statements state {phrase:?}, which this \
                     one does not: {description:?}"
                );
            }
        }
    }
}

/// The obligations a managed requirement's published statement STATES, in the words the
/// record states them in: the pack, the requirement, and the phrases that must appear in
/// its `description` byte for byte.
///
/// Source: the recorded `description` of each of these requirements on its step of the
/// `securityagent-catalog-list-security-requirements` fixture, as the reports that filed
/// the paraphrases quote it — the enumerations the statement lists, the parenthetical
/// examples it gives and the framework vocabulary it uses. Each phrase is fixed catalog
/// content: none of it comes from a request or from state.
///
/// These rows are what a paraphrase loses even when it keeps the statement's opening and
/// its voice, so they are asserted separately from the whole statements above, and they span
/// the three framework packs.
const RECORDED_STATEMENT_PHRASES: [(&str, &str, &[&str]); 9] = [
    (
        "srp-am-nist-csf",
        "forensic-readiness-and-evidence-integrity-for-workloads",
        &[
            "comprehensive, tamper-evident audit trails",
            "sufficient event data (actions, actors, timestamps, and context)",
            "integrity and provenance of that data so findings are reliable and legally \
             admissible",
        ],
    ),
    (
        "srp-am-pci-dss",
        "automated-audit-log-review-and-anomaly-detection",
        &[
            "sensitive data (such as cardholder data)",
            "(e.g., network controls, IDS/IPS, authentication)",
            "reviewed at least daily through automated means",
        ],
    ),
    (
        "srp-am-pci-dss",
        "cardholder-data-encryption-scope-isolation",
        &["Encryption alone is insufficient to remove cardholder data from PCI DSS scope"],
    ),
    (
        "srp-am-well-architected",
        "automated-remediation-with-oversight-architecture",
        &[
            "such as restoring required configurations, removing unauthorized changes, or \
             enforcing security policies",
            "validation before execution, monitoring of correction outcomes, and \
             safeguards against unintended impacts",
        ],
    ),
    (
        "srp-am-nist-csf",
        "incident-response-recovery-communication-planning",
        &[
            "pre-identifying internal and external stakeholders (such as customers, \
             regulators, partners, and supply chain contacts)",
            "defining notification timelines and escalation paths",
            "approved channels and messaging templates for both incident response and \
             recovery updates",
        ],
    ),
    (
        "srp-am-pci-dss",
        "cde-network-segmentation-and-traffic-control",
        &[
            "strict network segmentation around the cardholder data environment (CDE)",
            "deny-by-default traffic controls for both inbound and outbound flows",
        ],
    ),
    (
        "srp-am-well-architected",
        "automated-security-testing-architecture",
        &[
            "The design must specify the validation approach used to confirm security \
             controls are correctly implemented and functioning as intended.",
        ],
    ),
    (
        "srp-am-pci-dss",
        "cde-scope-documentation-and-data-flow-validation",
        &[
            "Workloads that store, process, or transmit cardholder data should maintain \
             comprehensive documentation of their Cardholder Data Environment (CDE) \
             scope.",
            "This includes an up-to-date inventory of all in-scope system components",
            "reviewed and confirmed at least annually (or every six months for service \
             providers) and upon any significant change to the in-scope environment.",
        ],
    ),
    (
        "srp-am-well-architected",
        "automated-vulnerability-management-architecture",
        &[
            "Architecture documents must define how vulnerabilities in the workload will \
             be identified and addressed throughout its lifecycle.",
            "The design must specify the approach for detecting vulnerabilities in \
             workload components including code, dependencies, operating systems, and \
             infrastructure.",
        ],
    ),
];

/// RULE: a managed requirement's `description` states the published statement's own
/// obligations in the statement's own words — the enumerations it lists, the parenthetical
/// examples it gives and the framework's vocabulary — so prose that keeps the opening and
/// re-words, re-orders or drops the rest is a different statement.
///
/// The rows are every statement whose obligations are on record, crossed with the two
/// readers that project a stored requirement, because catalog content does not vary with
/// the reader.
#[tokio::test]
async fn a_recorded_statement_states_its_published_obligations_verbatim() {
    let router = emulator();

    for (pack_id, name, phrases) in RECORDED_STATEMENT_PHRASES {
        let case = format!("{pack_id} / {name}");
        let summaries = list_all(&router, pack_id, &case).await;
        let summary = summaries
            .iter()
            .find(|summary| member(summary, "name").as_deref() == Some(name))
            .unwrap_or_else(|| panic!("case {case:?}: the listing does not report it"));
        let record = batch_get_one(&router, pack_id, name, &case).await;

        for (reader, payload) in [("the listing", summary), ("the batch read", &record)] {
            let description = member(payload, "description")
                .unwrap_or_else(|| panic!("case {case:?}: no description was reported"));
            for phrase in phrases {
                assert!(
                    description.contains(phrase),
                    "case {case:?} through {reader}: expected the statement to state the \
                     published words {phrase:?}, got {description:?}"
                );
            }
        }
    }
}
