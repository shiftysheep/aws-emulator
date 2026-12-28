// SPDX-License-Identifier: CC0-1.0

//! The requirement content the PCI DSS pack ships with: the workload requirements the pack
//! derives from PCI DSS v4.0.1, one table entry per requirement the pack defines, with the
//! standard's requirement GROUP as the entry's `domain`.
//!
//! Each `description` is the requirement's published statement — what must be in place and
//! what the design has to demonstrate — because an assessment driven from this pack is read
//! from `description`, and a summary line in place of the control statement would pass a
//! scope it never checked.
//!
//! WHICH TEXT IS WHICH: the pack's requirement NAMES and the count of them are recorded —
//! they are what a fresh account's `ListSecurityRequirements` reports for this pack. Where
//! the corpus states a statement's wording, it is written here VERBATIM, as the whole
//! string (the account-data classification, anti-malware, anti-phishing,
//! application-and-system-account, audit-log-protection, automated-audit-log-review,
//! cardholder-data-encryption-scope, CDE-segmentation-scope-minimization,
//! CDE-segmentation-traffic-control and CDE-scope-documentation requirements below — the
//! last of which the corpus quotes on its opening inventory and on the review cadence that
//! closes it).
//! The statements the corpus has not quoted are written in this pack's published voice — a
//! should-statement about what the workload, its components or its accounts have to do,
//! opening "Workloads that ... should ...", "Workload system components should ...", "The
//! workload should ..." or "The workload architecture should ...", the enumerated specifics
//! it includes with the control mechanisms it names, and a close stating the scope the
//! control covers or what its absence exposes — because that is the form every quoted
//! statement of this pack is published in, rather than the standard's own control language
//! and rather than a clause restating what the design should ensure. The `domain`,
//! `evaluation` and `remediation` beside each statement are
//! written to the published structure of the requirement group the entry belongs to, not
//! recorded. A later recording of the exact wording replaces what is here rather than
//! being judged equal to it.

use super::AwsManagedRequirement;

/// The requirements the PCI DSS pack ships with, complete: the fifty requirements the pack
/// defines, in name order.
pub const PCI_DSS_PACK_REQUIREMENTS: [AwsManagedRequirement; 50] = [
    AwsManagedRequirement {
        name: "account-data-classification-and-retention-controls",
        description: "Workloads that store, process, or transmit payment account data \
                      should clearly identify and classify cardholder data (CHD) \
                      elements—including PAN, cardholder name, expiration date, and \
                      service code—and sensitive authentication data (SAD) \
                      elements—including full track data, card verification codes, and \
                      PINs/PIN blocks. The architecture should enforce that SAD is never \
                      retained after transaction authorization, even in encrypted form. \
                      PAN, if stored post-authorization, should be rendered unreadable \
                      through cryptographic means or equivalent protection. Third-party \
                      services handling account data on behalf of the workload should be \
                      subject to documented accountability for data protection.",
        domain: "ProtectAccountData",
        evaluation: "Check that stored account data is classified into CHD and SAD \
                     elements, that no SAD persists after authorization, that stored PANs \
                     are unreadable, and that the retention process deletes what is no \
                     longer needed.",
        remediation: Some(
            "Classify every store holding account data, remove sensitive authentication \
             data once authorization completes, render stored PANs unreadable, and run \
             the deletion the retention policy requires.",
        ),
    },
    AwsManagedRequirement {
        name: "anti-malware-protection-for-workload-components",
        description: "Workload system components should be protected against malicious \
                      software through deployment of anti-malware capabilities that \
                      detect, block, or contain known malware types. The solution should \
                      provide real-time or continuous protection, maintain current threat \
                      definitions via automatic updates, and generate audit logs. \
                      Components assessed as not susceptible to malware (e.g., certain \
                      serverless functions or hardened containers) should be documented \
                      with periodic re-evaluation of that determination.",
        domain: "MaintainVulnerabilityManagement",
        evaluation: "Check that components susceptible to malware run an anti-malware \
                     capability giving real-time or continuous protection, that its threat \
                     definitions update automatically, that it generates audit logs, and \
                     that every component assessed as not susceptible carries a documented \
                     and periodically re-evaluated determination.",
        remediation: Some(
            "Deploy anti-malware capabilities that detect, block or contain known malware \
             on the components susceptible to it, keep their threat definitions updated \
             automatically, retain the audit logs they generate, and document and \
             re-evaluate each component assessed as not susceptible.",
        ),
    },
    AwsManagedRequirement {
        name: "anti-phishing-controls-for-workload-communications",
        description: "The workload should implement technical and automated mechanisms to \
                      detect and protect against phishing attacks targeting personnel who \
                      access in-scope system components. This includes anti-spoofing \
                      controls for workload-owned domains and automated filtering or \
                      inspection of inbound communications. A combination of approaches is \
                      recommended to reduce reliance on human judgment for identifying \
                      malicious communications.",
        domain: "MaintainVulnerabilityManagement",
        evaluation: "Check that anti-spoofing controls cover the workload's own domains, \
                     that inbound communications are filtered or inspected automatically, \
                     and that the mechanisms combined do not leave the identification of a \
                     malicious communication to human judgment alone.",
        remediation: Some(
            "Deploy anti-spoofing controls for the workload's domains together with \
             automated filtering or inspection of inbound communications, combining \
             approaches so that identifying a malicious communication does not rely on \
             human judgment.",
        ),
    },
    AwsManagedRequirement {
        name: "application-and-system-account-security-management",
        description: "Application and system accounts should be strictly managed to ensure \
                      they are used only for their intended purpose and are not susceptible \
                      to misuse. These accounts pose elevated security risk due to their \
                      privileged access (e.g., programmatic database access) and should be \
                      designed to prevent interactive login where possible, avoid \
                      hard-coded credentials, and protect authentication factors against \
                      compromise through rotation and complexity requirements.",
        domain: "ImplementStrongAccessControl",
        evaluation: "Check that each application and system account is used only for its \
                     intended purpose, that interactive login is prevented where possible, \
                     that no credential is hard-coded, and that its authentication factors \
                     are protected by rotation and complexity requirements.",
        remediation: Some(
            "Scope every application and system account to its intended purpose, prevent \
             interactive login where possible, move hard-coded credentials into a managed \
             store, and protect their authentication factors with rotation and complexity \
             requirements.",
        ),
    },
    AwsManagedRequirement {
        name: "audit-log-protection-integrity-and-retention",
        description: "Audit logs generated by the workload should be protected from \
                      unauthorized access, modification, and destruction to ensure their \
                      integrity and availability for security investigations. Logs should \
                      be centralized to tamper-resistant storage, monitored for integrity \
                      changes, and retained for a minimum of 12 months with at least three \
                      months immediately accessible for analysis. This ensures that even \
                      if a workload component is compromised, the audit trail remains \
                      intact and useful for forensic investigation.",
        domain: "MonitorAndTestNetworks",
        evaluation: "Check that audit logs are centralized to tamper-resistant storage, \
                     that their integrity is monitored for change, and that they are \
                     retained for at least 12 months with at least three months \
                     immediately accessible for analysis.",
        remediation: Some(
            "Centralize audit logs to storage the logged components cannot modify, monitor \
             them for integrity changes, and retain them for a minimum of 12 months, \
             keeping at least the most recent three months immediately accessible.",
        ),
    },
    AwsManagedRequirement {
        name: "automated-audit-log-review-and-anomaly-detection",
        description: "The workload should implement automated mechanisms for continuous \
                      review of audit logs to identify anomalies, exceptions, and \
                      suspicious activity. Logs from components that store, process, or \
                      transmit sensitive data (such as cardholder data), components \
                      performing security functions (e.g., network controls, IDS/IPS, \
                      authentication), and all critical system components should be \
                      reviewed at least daily through automated means. Exceptions and \
                      anomalies identified during log review should be triaged, \
                      prioritized, and escalated through a defined process to reduce the \
                      window of exposure from potential breaches.",
        domain: "MonitorAndTestNetworks",
        evaluation: "Check that an automated mechanism reviews the audit logs for \
                     anomalies, exceptions and suspicious activity, that the logs of the \
                     components handling cardholder data, the components performing \
                     security functions and all critical system components are reviewed at \
                     least daily, and that each exception and anomaly the review raises is \
                     triaged, prioritized and escalated through a defined process.",
        remediation: Some(
            "Put the audit log sources under automated review, review the logs of the \
             cardholder-data, security-function and critical system components at least \
             daily, and triage, prioritize and escalate each exception and anomaly the \
             review identifies through a defined process.",
        ),
    },
    AwsManagedRequirement {
        name: "cardholder-data-encryption-scope-isolation",
        description: "Workloads that handle cardholder data should architect encryption and \
                      key management such that encrypted cardholder data is isolated from \
                      decryption keys and key management processes. Encryption alone is \
                      insufficient to remove cardholder data from PCI DSS scope; the design \
                      should ensure that systems storing encrypted cardholder data do not \
                      co-reside with or have access to decryption keys. Where third-party \
                      service providers are involved, responsibilities for encryption, key \
                      management, and applicable security controls should be clearly \
                      defined and documented.",
        domain: "ProtectAccountData",
        evaluation: "Check that every store of cardholder data is covered by cryptography, \
                     that no system holding the ciphertext co-resides with or can reach \
                     the decryption keys and the processes managing them, and that the \
                     encryption, key management and security control responsibilities of \
                     each third-party service provider involved are documented.",
        remediation: Some(
            "Encrypt every store of cardholder data, move the keys and their management to \
             a service whose access path is separate from the data store's so the store \
             neither co-resides with nor can reach them, and document which encryption, \
             key management and security control responsibilities each third-party service \
             provider carries.",
        ),
    },
    AwsManagedRequirement {
        name: "cde-network-segmentation-and-scope-minimization",
        description: "Workloads that store, process, or transmit cardholder data (CHD) or \
                      sensitive authentication data (SAD) should implement network \
                      segmentation to isolate the cardholder data environment (CDE) from \
                      other system components. The architecture should clearly identify \
                      all locations and flows of account data, minimize the number of \
                      components with access to CHD/SAD, and ensure that out-of-scope \
                      components cannot impact the security of cardholder data even if \
                      compromised.",
        domain: "BuildAndMaintainSecureNetworks",
        evaluation: "Check that network segmentation isolates the cardholder data \
                     environment from the other system components, that every location and \
                     flow of account data is identified, that the components with access \
                     to cardholder or sensitive authentication data are kept to a minimum, \
                     and that a compromised out-of-scope component cannot affect the \
                     security of cardholder data.",
        remediation: Some(
            "Segment the cardholder data environment away from the other system \
             components, record every location and flow of account data, cut the \
             components that can reach cardholder or sensitive authentication data down to \
             the ones that need it, and keep the out-of-scope components off every path \
             into it.",
        ),
    },
    AwsManagedRequirement {
        name: "cde-network-segmentation-and-traffic-control",
        description: "The workload architecture should enforce strict network segmentation \
                      around the cardholder data environment (CDE), implementing \
                      deny-by-default traffic controls for both inbound and outbound \
                      flows. Network security controls (such as firewalls, security \
                      groups, network ACLs, or equivalent mechanisms) should ensure that \
                      only explicitly authorized and necessary traffic is permitted to and \
                      from components that process or store cardholder data. Systems \
                      storing cardholder data should not be directly accessible from \
                      untrusted networks, and anti-spoofing measures should be in place to \
                      prevent forged source addresses from reaching trusted network \
                      segments.",
        domain: "BuildAndMaintainSecureNetworks",
        evaluation: "Check that only explicitly authorized and necessary traffic reaches \
                     or leaves the components that process or store cardholder data, that \
                     the default in both directions is deny, that no system storing \
                     cardholder data is directly accessible from an untrusted network, and \
                     that anti-spoofing measures reject forged source addresses at the \
                     trusted boundary.",
        remediation: Some(
            "Restrict traffic to and from the cardholder data environment to the explicitly \
             authorized flows in both directions, default the rest to deny, remove every \
             direct path from an untrusted network to a system storing cardholder data, and \
             add anti-spoofing filtering at the trusted boundary.",
        ),
    },
    AwsManagedRequirement {
        name: "cde-scope-documentation-and-data-flow-validation",
        description: "Workloads that store, process, or transmit cardholder data should \
                      maintain comprehensive documentation of their Cardholder Data \
                      Environment (CDE) scope. This includes an up-to-date inventory of \
                      all in-scope system components, the people and processes that \
                      interact with account data, and the account data flows between them, \
                      together with the connected-to and security-impacting components \
                      that can affect the security of the CDE without storing account data \
                      themselves. The documented scope should be validated against the \
                      deployed environment so that no undocumented account data flow or \
                      store exists outside it, and the scope documentation should be \
                      reviewed and confirmed at least annually (or every six months for \
                      service providers) and upon any significant change to the in-scope \
                      environment.",
        domain: "InformationSecurityPolicy",
        evaluation: "Check that the scope record covers people, processes and technology \
                     with their account data flows, and that a periodic validation looks \
                     for undocumented flows and stores.",
        remediation: Some(
            "Document the scope and its account data flows, and run a periodic validation \
             that searches for flows and stores the documentation does not name.",
        ),
    },
    AwsManagedRequirement {
        name: "comprehensive-audit-logging-for-sensitive-data-access",
        description: "Workloads that hold payment account data should produce an audit \
                      record of all access to system components and to that data \
                      sufficient to reconstruct who did what. The architecture should \
                      state the events it records — individual user access to account \
                      data, actions taken by administrative or privileged accounts, access \
                      to the audit trails themselves, invalid access attempts, changes to \
                      identification and authentication mechanisms, and the starting, \
                      stopping, or pausing of logging. Each record should identify the user \
                      or process, the type of event, the date and time, whether it \
                      succeeded, its origin, and the data or component affected. An audit \
                      record missing any of those elements cannot attribute an action to an \
                      individual or place it in sequence, which is what reconstructing an \
                      incident depends on.",
        domain: "MonitorAndTestNetworks",
        evaluation: "Check that access to components and account data is logged and that \
                     each record carries the identity, event type, timestamp, outcome, \
                     origin and affected resource.",
        remediation: Some(
            "Log every access to system components and account data with the identity, \
             event type, timestamp, outcome, origin and affected resource.",
        ),
    },
    AwsManagedRequirement {
        name: "continuous-security-control-monitoring-and-failure-response",
        description: "Workloads should be designed so that their critical security \
                      controls are monitored and the failure of one is detected and \
                      answered promptly. The architecture should list the controls under \
                      monitoring — such as network security controls, segmentation, \
                      anti-malware, logging, and access control mechanisms — how a failure \
                      of each is detected, and who is alerted. A failed control should be \
                      restored, its cause identified, the exposure that occurred while it \
                      was down recorded, and any additional measures taken for the duration \
                      of the failure. A critical security control that fails silently \
                      leaves the environment unprotected for as long as nobody notices, and \
                      leaves no record of what was exposed in the interval.",
        domain: "MonitorAndTestNetworks",
        evaluation: "Check that critical controls are monitored for failure, that failures \
                     alert an owner, and that the response records the cause and the \
                     exposure during the outage.",
        remediation: Some(
            "Monitor each critical control for failure, alert an owner when one fails, and \
             record the cause and the exposure until it is restored.",
        ),
    },
    AwsManagedRequirement {
        name: "cryptographic-agility-and-technology-lifecycle-risk",
        description: "Workloads should be designed to change the cryptography they rely \
                      on before that cryptography becomes untrusted. The architecture \
                      should inventory the algorithms, key sizes, protocols, and \
                      certificate authorities in use and track industry guidance and \
                      vendor support for each, so that a primitive weakened by \
                      cryptanalysis, deprecated by the industry, or abandoned by its vendor \
                      is identified before it is relied on. The design should show that a \
                      primitive can be replaced without redesigning the components that \
                      depend on it. Cryptography embedded directly in the components that \
                      use it cannot be changed on the timescale a deprecation announcement \
                      allows, which is how a workload comes to protect account data with an \
                      algorithm no longer considered strong.",
        domain: "ProtectAccountData",
        evaluation: "Check that the cryptography in use is inventoried and tracked against \
                     current guidance, and that a primitive can be replaced without \
                     redesigning its dependants.",
        remediation: Some(
            "Inventory the cryptography in use, track it against current guidance, and \
             isolate it behind an interface so a primitive can be replaced.",
        ),
    },
    AwsManagedRequirement {
        name: "cryptographic-key-management-for-stored-account-data",
        description: "Workloads that protect stored account data with cryptography should \
                      manage the keys over their whole lifecycle with strict access \
                      control. The architecture should state how keys are generated, \
                      distributed, stored, rotated, retired, and destroyed, and how \
                      key-encrypting keys are kept separate from the data keys they \
                      protect and stored at least as strongly. Access to clear-text key \
                      material should be limited to the fewest custodians necessary, each \
                      acknowledging their responsibility in writing, and a key suspected of \
                      compromise should be retired and replaced with the data it protects \
                      re-encrypted. Keys managed without a defined lifecycle outlive the \
                      data they protect and accumulate holders, so the cryptography \
                      protecting stored account data becomes only as strong as the least \
                      protected copy of its key.",
        domain: "ProtectAccountData",
        evaluation: "Check that the key lifecycle is defined end to end, that \
                     key-encrypting keys are stored apart from the data keys, and that \
                     clear-text key access is limited to acknowledged custodians.",
        remediation: Some(
            "Define the key lifecycle from generation to destruction, separate \
             key-encrypting keys from data keys, and limit clear-text key access to \
             acknowledged custodians.",
        ),
    },
    AwsManagedRequirement {
        name: "documented-security-control-rationale-and-objectives",
        description: "Workloads should be designed so that each security control they \
                      implement has a recorded objective and rationale, allowing a \
                      reviewer to judge whether it meets its intent. The architecture \
                      should state what each control is intended to achieve, the \
                      requirement or the risk it addresses, and how its effectiveness is \
                      measured, together with the evidence the control produces to show it \
                      is operating as intended. Where a control differs from the one the \
                      standard describes, the rationale should state how the alternative \
                      meets the same objective. A control implemented without a recorded \
                      objective can be assessed as present but not as effective, so a \
                      control that has quietly stopped meeting its intent goes on being \
                      counted as coverage.",
        domain: "InformationSecurityPolicy",
        evaluation: "Check that each control records its objective, its effectiveness \
                     measure and the evidence it produces.",
        remediation: Some(
            "Record the objective, the effectiveness measure and the evidence for every \
             control the workload implements.",
        ),
    },
    AwsManagedRequirement {
        name: "incident-response-and-recovery-workflow",
        description: "Workloads that handle payment account data should have an incident \
                      response and recovery workflow that is documented, assigned, and \
                      exercised. The architecture should state the roles and \
                      responsibilities, the notification and escalation path — including \
                      the payment brands, acquirers, and regulators that have to be told \
                      and the timeframe each is owed — the containment and eradication \
                      steps, and the recovery and verification steps. The workflow should \
                      be exercised at least annually, and a review should feed the result \
                      of each response back into the plan. A response plan that is \
                      documented but never exercised fails at the point it is needed, and a \
                      notification path assembled during an incident misses the deadlines \
                      the payment brands and regulators set.",
        domain: "InformationSecurityPolicy",
        evaluation: "Check that the workflow names roles, notification and escalation, \
                     containment, recovery and verification steps, and that it is \
                     exercised and reviewed.",
        remediation: Some(
            "Document the incident response and recovery workflow with its roles and \
             steps, exercise it, and feed each review back into the plan.",
        ),
    },
    AwsManagedRequirement {
        name: "intrusion-detection-file-integrity-and-page-tamper",
        description: "Workloads should be designed to detect intrusion and the \
                      unauthorized modification of the components and the content they \
                      serve. The architecture should show network intrusion detection or \
                      prevention at the points traffic enters, change detection on \
                      critical files and configuration, and detection of unauthorized \
                      modification of the HTTP headers and the script content delivered to \
                      a payment page in a consumer's browser, with each detection routed to \
                      an owner for action and the signatures and baselines kept current. \
                      Payment page tampering and file modification are how account data is \
                      skimmed after it leaves the environment's own components, so a \
                      workload watching only its network traffic sees neither the altered \
                      script nor the changed configuration that let it in.",
        domain: "MonitorAndTestNetworks",
        evaluation: "Check that intrusion detection covers the entry points, that critical \
                     file and configuration changes are detected, that payment page \
                     tampering is detected, and that each detection reaches an owner.",
        remediation: Some(
            "Deploy intrusion detection at the traffic entry points, change detection on \
             critical files, and tamper detection on delivered content, and route the \
             alerts to an owner.",
        ),
    },
    AwsManagedRequirement {
        name: "least-privilege-access-control-with-default-deny",
        description: "Workloads that hold payment account data should grant access to \
                      system components and to that data on least privilege, from a \
                      default-deny position. The architecture should define access by role \
                      and business need, grant only the privileges that role exercises, \
                      and deny everything not explicitly allowed, with the approval each \
                      grant required recorded and a periodic review confirming it is still \
                      needed. Access assigned by job classification and function, rather \
                      than individual by individual, keeps each grant answerable to a \
                      documented business need. Access control that permits by default, or \
                      that accumulates privileges as people change roles, leaves identities \
                      reaching account data for reasons nobody can state and nobody \
                      approved.",
        domain: "ImplementStrongAccessControl",
        evaluation: "Check that access is defined per role from business need, that \
                     anything not allowed is denied, and that each grant carries an \
                     approval and a periodic review.",
        remediation: Some(
            "Define access per role from business need, default the rest to deny, and \
             record the approval and the review of every grant.",
        ),
    },
    AwsManagedRequirement {
        name: "mfa-for-cardholder-data-environment-access",
        description: "Workloads that operate a cardholder data environment should require \
                      more than one authentication factor for all access into it. The \
                      architecture should show multi-factor authentication for \
                      administrative access, for remote access originating from outside \
                      the network, and for all personnel access into the environment. The \
                      factors should be independent of each other, so that compromising one \
                      does not grant the other, the mechanism should resist replay, and \
                      access should be granted only after every factor has succeeded. \
                      Single-factor access into a cardholder data environment makes a \
                      stolen or guessed password sufficient to reach account data, which is \
                      the path most commonly taken into these environments.",
        domain: "ImplementStrongAccessControl",
        evaluation: "Check that administrative, remote and personnel access into the \
                     environment all require independent factors and that the mechanism \
                     resists replay.",
        remediation: Some(
            "Require multi-factor authentication on every path into the cardholder data \
             environment, with independent factors and replay-resistant verification.",
        ),
    },
    AwsManagedRequirement {
        name: "multi-tenant-isolation-and-per-tenant-security",
        description: "Workloads that serve multiple tenants should isolate each tenant's \
                      data and processes from the others and allow each to be assessed on \
                      its own. The architecture should state the isolation boundary and the \
                      mechanisms enforcing it at the compute, network, storage, and \
                      identity layers, and a tenant should be able to obtain the logs, \
                      evidence, and assessment results about its own environment without \
                      reaching another tenant's. A provider operating a shared environment \
                      remains accountable for the isolation itself and for the controls \
                      each tenant inherits from it. Isolation left to application logic \
                      alone fails whenever that logic does, so one tenant's compromise \
                      becomes every tenant's exposure and no tenant can be assessed on its \
                      own.",
        domain: "BuildAndMaintainSecureNetworks",
        evaluation: "Check that the tenant isolation boundary is enforced at every layer \
                     and that a tenant can obtain evidence about its own environment \
                     only.",
        remediation: Some(
            "Enforce the tenant boundary at the compute, network, storage and identity \
             layers, and scope each tenant's evidence to its own environment.",
        ),
    },
    AwsManagedRequirement {
        name: "network-architecture-and-data-flow-documentation",
        description: "Workloads that store, process, or transmit payment account data \
                      should maintain current diagrams of their network architecture and \
                      of every account data flow. The architecture should show all \
                      connections between the cardholder data environment and other \
                      networks, including wireless networks and third-party connections, \
                      identify each system component in scope, and be reviewed and updated \
                      whenever the environment changes. The diagrams are what every scoping \
                      decision, segmentation test, and control placement is derived from, \
                      so diagrams that lag the environment lead to controls applied to a \
                      topology that no longer exists and to connections nobody assessed.",
        domain: "BuildAndMaintainSecureNetworks",
        evaluation: "Check that network and data flow diagrams exist, cover every \
                     connection into the environment, and are updated when it changes.",
        remediation: Some(
            "Produce network and account data flow diagrams covering every connection into \
             the environment, and update them with each change.",
        ),
    },
    AwsManagedRequirement {
        name: "network-config-security-and-internal-address-protection",
        description: "Workloads should be designed so that their network configuration is \
                      secured and their internal addressing is not disclosed to untrusted \
                      networks. The architecture should show that configuration files and \
                      rule sets are protected and change controlled and that internal \
                      addresses and routing information are not published to untrusted \
                      parties, with any disclosure that is authorized documented together \
                      with the party receiving it. Network address translation, placing \
                      components behind proxies, and withholding route advertisements for \
                      private networks all keep the internal topology out of reach. \
                      Disclosed addressing hands an attacker the map of the environment, \
                      and network configuration that is not change controlled lets a rule \
                      be widened without anyone able to say when or by whom.",
        domain: "BuildAndMaintainSecureNetworks",
        evaluation: "Check that network configuration is access controlled and change \
                     controlled, and that internal addressing is not disclosed to \
                     untrusted networks without documented authorization.",
        remediation: Some(
            "Protect and change-control the network configuration, and stop internal \
             addressing and routing information reaching untrusted networks.",
        ),
    },
    AwsManagedRequirement {
        name: "network-security-controls-for-traffic-segmentation",
        description: "Workloads should be designed so that network security controls \
                      separate trusted from untrusted networks and restrict the traffic \
                      between segments to what is required. The architecture should \
                      document the segments, the controls between them, and the permitted \
                      ports, protocols, and directions with their business justification, \
                      and those rule sets should be reviewed periodically against the \
                      documented flows. Traffic between a trusted and an untrusted network \
                      should be restricted in both directions, with everything not \
                      explicitly permitted denied. Rules that accumulate without review \
                      come to permit traffic no business need justifies, and the segment \
                      boundary stops being the boundary the scope was drawn around.",
        domain: "BuildAndMaintainSecureNetworks",
        evaluation: "Check that segments are separated by a control whose permitted ports, \
                     protocols and directions are documented, justified and reviewed.",
        remediation: Some(
            "Place a network security control between each pair of segments and restrict \
             it to the documented, justified ports and directions.",
        ),
    },
    AwsManagedRequirement {
        name: "pan-display-masking-and-storage-protection",
        description: "Workloads that display or store a primary account number should mask \
                      it when it is displayed and render it unreadable wherever it is \
                      stored. The architecture should state the maximum digits each role is \
                      permitted to see — no more than the first six and the last four for \
                      anyone without a documented business need for the full number — and \
                      the legitimate business need justifying any broader view. The design \
                      should specify the mechanism—strong one-way hashing of the entire PAN \
                      with a salt, truncation, tokenization, or strong cryptography with \
                      associated key management—that protects the stored value, and should \
                      prevent a hashed and a truncated version of the same PAN from being \
                      correlated to reconstruct it. An unmasked display or a readable \
                      stored PAN exposes the account number to everyone who reaches the \
                      screen or the store, whatever protects the path between them.",
        domain: "ProtectAccountData",
        evaluation: "Check that displayed PANs are masked to the digits each role may see \
                     and that stored PANs are hashed, truncated, tokenized or encrypted.",
        remediation: Some(
            "Mask displayed PANs to the digits each role needs and render stored PANs \
             unreadable by hashing, truncation, tokenization or strong cryptography.",
        ),
    },
    AwsManagedRequirement {
        name: "pci-dss-scope-documentation-and-change-impact-assessment",
        description: "Workloads subject to the standard should document the scope of the \
                      environment it applies to, confirm that scope at least annually, and \
                      reassess it whenever it changes. The architecture should record the \
                      scoping decision, its basis, and the components it places in scope, \
                      including those that could affect the security of the environment \
                      without storing account data themselves. A change to systems, data \
                      flows, or third parties should trigger an assessment of its impact on \
                      the scope and on the controls inside it, performed before the change \
                      takes effect. Scope confirmed only at assessment time drifts with \
                      every change made between assessments, so components enter the \
                      environment without the controls the standard requires of them.",
        domain: "InformationSecurityPolicy",
        evaluation: "Check that the scope and its basis are recorded, confirmed \
                     periodically, and reassessed when systems, flows or third parties \
                     change.",
        remediation: Some(
            "Record the scope and its basis, confirm it periodically, and make a change to \
             systems, flows or third parties trigger a scope impact assessment.",
        ),
    },
    AwsManagedRequirement {
        name: "penetration-testing-readiness-and-remediation",
        description: "Workloads that handle payment account data should be penetration \
                      tested on a defined schedule and after significant change, with the \
                      findings remediated and retested. The architecture should state the \
                      scope and method of the test — the network and application layers \
                      covered, the segmentation controls exercised, and whether the test \
                      runs from inside or from outside the environment — and the \
                      independence of the tester from the team that built what is tested. \
                      Exploitable findings should be corrected and a retest should confirm \
                      the correction. A penetration test whose findings are recorded but \
                      neither remediated nor retested documents an exploitable path without \
                      closing it, and segmentation left untested is relied on as a scope \
                      boundary with no evidence that it holds.",
        domain: "MonitorAndTestNetworks",
        evaluation: "Check that penetration tests run on schedule and after significant \
                     change by an independent tester, and that exploitable findings are \
                     corrected and retested.",
        remediation: Some(
            "Schedule independent penetration tests, repeat them after significant change, \
             and correct and retest every exploitable finding.",
        ),
    },
    AwsManagedRequirement {
        name: "poi-device-inventory-and-integrity-management",
        description: "Workloads that capture payment card data through devices people \
                      interact with physically should inventory those devices and protect \
                      them from tampering and substitution. The architecture should record \
                      each device with its make, model, location, and serial number or \
                      other unique identifier, the periodic inspection that detects \
                      tampering and substitution, and the training given to the personnel \
                      who perform it. A device failing inspection should trigger a defined \
                      response that removes it from service and reports it. Devices people \
                      interact with physically are attacked physically rather than over the \
                      network — skimmers are added and whole terminals swapped — so a \
                      device that is not inventoried is one nobody notices has been \
                      replaced, and account data is captured before any system control \
                      applies.",
        domain: "ImplementStrongAccessControl",
        evaluation: "Check that interaction devices are inventoried with location and \
                     serial number, inspected periodically by trained personnel, and \
                     removed from service when they fail inspection.",
        remediation: Some(
            "Inventory the interaction devices, inspect them periodically for tampering \
             and substitution, train the inspectors, and act on a failed inspection.",
        ),
    },
    AwsManagedRequirement {
        name: "programmatic-access-control-for-cardholder-data-stores",
        description: "Workloads that hold account data in a store reached by code should \
                      mediate and restrict that programmatic access. The architecture \
                      should show that applications and services reach account data \
                      through controlled interfaces — stored procedures, service APIs, or \
                      equivalent mechanisms — under their own identities, that direct or \
                      administrative query access is limited to the fewest identities \
                      necessary, and that every such access is logged and attributable to \
                      an individual. Application and system accounts reaching the store \
                      should be prevented from interactive login. Direct query access held \
                      broadly turns a single compromised application credential into bulk \
                      access to account data, with no record of which rows were read.",
        domain: "ImplementStrongAccessControl",
        evaluation: "Check that programmatic access to account data goes through \
                     controlled interfaces under per-service identities, that direct query \
                     access is minimal, and that all of it is logged.",
        remediation: Some(
            "Mediate programmatic access to account data through controlled interfaces \
             with per-service identities, minimise direct query access, and log every \
             access.",
        ),
    },
    AwsManagedRequirement {
        name: "protection-of-security-posture-artifacts",
        description: "Workloads should be designed so that the evidence and artifacts \
                      demonstrating their security posture are themselves protected. The \
                      architecture should state where configuration baselines, scan \
                      results, logs, test reports, and attestations are held, who may \
                      change them, how their integrity is assured, and the period each is \
                      retained for. These artifacts are the evidence that the controls were \
                      in place at a given time, so they should be protected at least as \
                      strongly as the environment they describe. Posture artifacts an \
                      attacker or an insider can alter or delete let a failed control be \
                      presented as a passing one, and leave an assessment resting on \
                      evidence that cannot be trusted.",
        domain: "MonitorAndTestNetworks",
        evaluation: "Check that posture artifacts are held in a controlled location with \
                     restricted write access, integrity assurance and a stated retention.",
        remediation: Some(
            "Store the posture artifacts in a controlled location, restrict who may change \
             them, assure their integrity, and set their retention.",
        ),
    },
    AwsManagedRequirement {
        name: "public-facing-web-application-attack-protection",
        description: "Workloads that expose a public-facing web application should protect \
                      it against the attacks it is exposed to continuously, and not only \
                      at release. The architecture should show either an automated \
                      technical solution that detects and prevents web-based attacks in \
                      front of the application — a web application firewall or equivalent, \
                      placed to inspect all traffic, configured to block or alert, and kept \
                      current — or a documented program of review and correction, and \
                      should demonstrate how the coverage and effectiveness of that \
                      protection are confirmed. Public-facing applications are attacked \
                      continuously by automated tooling, so protection that exists only as \
                      a pre-release review leaves the application exposed to everything \
                      discovered after it shipped.",
        domain: "MaintainVulnerabilityManagement",
        evaluation: "Check that each public-facing web application is covered \
                     continuously by an automated attack-prevention solution or a \
                     documented review programme whose effectiveness is confirmed.",
        remediation: Some(
            "Place an automated web attack detection and prevention solution in front of \
             each public-facing application, or run and evidence the equivalent review \
             programme.",
        ),
    },
    AwsManagedRequirement {
        name: "regular-vulnerability-scanning-and-remediation",
        description: "Workloads should be designed to be scanned for vulnerabilities on a \
                      defined schedule, internally and externally, with the findings \
                      resolved. The architecture should state the scan scope and frequency, \
                      the authentication the scans use, and the risk ranking applied to \
                      findings. Internal scans should be authenticated and run at least \
                      quarterly and after any significant change, external scans should be \
                      performed by an approved scanning vendor, and each finding should be \
                      remediated within the window for its rank with a rescan confirming \
                      resolution. Scanning that is unauthenticated, infrequent, or not \
                      followed by a rescan reports a smaller set of vulnerabilities than the \
                      environment actually carries, and never establishes that any of them \
                      was fixed.",
        domain: "MaintainVulnerabilityManagement",
        evaluation: "Check that internal and external scans run on schedule with the \
                     stated authentication, that findings are ranked and remediated in \
                     their window, and that a rescan confirms resolution.",
        remediation: Some(
            "Run internal and external vulnerability scans on schedule, rank the findings, \
             remediate within the window for each rank, and rescan to confirm.",
        ),
    },
    AwsManagedRequirement {
        name: "sad-non-retention-after-authorization",
        description: "Workloads that process payment transactions should not retain \
                      sensitive authentication data after authorization has completed, \
                      whether or not it is encrypted. The architecture should identify \
                      every place such data could persist—including logs, traces, caches, \
                      message queues, debugging output, and backups—and the design should \
                      show the mechanism that prevents it being written at all or renders \
                      it unrecoverable once authorization completes. Full track data, card \
                      verification codes, and PIN blocks may be held only for as long as the \
                      authorization needs them, whatever protection is applied to them. \
                      Sensitive authentication data retained after authorization is the \
                      most valuable data an attacker can take from the environment, because \
                      it is sufficient on its own to counterfeit a card or authorize a \
                      transaction.",
        domain: "ProtectAccountData",
        evaluation: "Check every place sensitive authentication data could persist, \
                     including logs, traces, caches, queues and backups, and that a \
                     mechanism prevents or removes it after authorization.",
        remediation: Some(
            "Stop sensitive authentication data being written to logs, traces, caches, \
             queues and backups, and delete what authorization has already completed on.",
        ),
    },
    AwsManagedRequirement {
        name: "scheduled-security-activities-and-change-triggered-reviews",
        description: "Workloads should be designed so that recurring security activities \
                      are performed on their defined frequency and a significant change \
                      triggers the reviews that change affects. The architecture should \
                      list each activity with its frequency and owner and the evidence \
                      that it ran, together with the changes that cause an activity to be \
                      performed ahead of its schedule. Where the frequency is set by the \
                      workload rather than prescribed, the analysis behind it should be \
                      recorded and revisited. An activity with no owner or no evidence of \
                      having run is indistinguishable from one that never ran, and a \
                      significant change that does not trigger the reviews it affects \
                      leaves the environment assessed against the version of itself that \
                      preceded the change.",
        domain: "InformationSecurityPolicy",
        evaluation: "Check that each recurring activity has a frequency, an owner and \
                     evidence that it ran, and that defined changes trigger it early.",
        remediation: Some(
            "List the recurring security activities with their frequency and owner, keep \
             the evidence each ran, and trigger them on the changes that affect them.",
        ),
    },
    AwsManagedRequirement {
        name: "secure-change-management-and-environment-separation",
        description: "Workloads should be designed so that changes reach production \
                      through a controlled process and production is separated from the \
                      environments changes are developed and tested in. The architecture \
                      should show the approval, testing, and rollback of each change, the \
                      separation of duties between those who develop and those who release, \
                      and the separation of the production environment from the development \
                      and test environments by access control as well as by network. \
                      Production account data should not be used for testing or \
                      development, and test data and test accounts should be removed before \
                      a component goes live. Changes reaching production without approval \
                      or a rollback path turn a mistake into an outage or an exposure, and \
                      live account data copied into a test environment extends the scope to \
                      systems built without any of these controls.",
        domain: "MaintainVulnerabilityManagement",
        evaluation: "Check that changes carry approval, testing and a rollback, that \
                     development and release duties are separated, and that production \
                     account data does not appear in test environments.",
        remediation: Some(
            "Require approval, testing and a rollback plan for each change, separate the \
             develop and release duties, and keep production account data out of test \
             environments.",
        ),
    },
    AwsManagedRequirement {
        name: "secure-configuration-and-system-hardening",
        description: "Workloads should be designed so that system components are \
                      configured and hardened to a defined standard before they carry \
                      traffic or data. The architecture should state the configuration \
                      standard applied, the removal or disabling of unnecessary services, \
                      functions, accounts, and default credentials, and the single primary \
                      function per component where that is required, with drift from the \
                      standard detected and corrected. Vendor defaults—passwords, community \
                      strings, sample content, and accounts shipped enabled—should be \
                      changed or removed before a component carries traffic or data. \
                      Default credentials and unnecessary services are published and \
                      scanned for continuously, so a component deployed without hardening \
                      is compromised by commodity tooling rather than by an attacker who \
                      had to find it.",
        domain: "BuildAndMaintainSecureNetworks",
        evaluation: "Check that components are deployed from a hardening standard with \
                     defaults changed and unnecessary services removed, and that drift \
                     from the standard is detected.",
        remediation: Some(
            "Deploy each component from the hardening standard, change default \
             credentials, disable what it does not need, and detect drift from the \
             standard.",
        ),
    },
    AwsManagedRequirement {
        name: "secure-data-channel-scoping-and-unintended-data-handling",
        description: "Workloads that exchange data with other parties should scope those \
                      channels so that account data is neither sent nor received where it \
                      was not intended. The architecture should identify the interfaces \
                      that may carry account data and the validation that rejects it on \
                      interfaces that must not, so that data which nonetheless arrives is \
                      detected and removed rather than silently stored. Email, chat, \
                      support tickets, and file uploads are the channels account data \
                      reaches unintentionally, and a workload that can receive it there \
                      should have an agreed process for handling and deleting it. Account \
                      data stored on an interface nobody scoped it to extends the \
                      environment into systems that were never assessed, and the exposure \
                      surfaces only when one of them is breached.",
        domain: "ProtectAccountData",
        evaluation: "Check which interfaces may carry account data, that the others reject \
                     it, and that data arriving unintentionally is detected and removed.",
        remediation: Some(
            "Declare the interfaces permitted to carry account data, reject it elsewhere, \
             and detect and remove what arrives unintentionally.",
        ),
    },
    AwsManagedRequirement {
        name: "secure-data-lifecycle-and-media-destruction",
        description: "Workloads that store payment account data should secure that data and \
                      the media holding it through to destruction. The architecture should \
                      state how media is inventoried and classified and how it is \
                      protected in storage and in transfer, including the secured transport \
                      and the approval needed to move it. Data should be rendered \
                      unrecoverable once it is no longer needed, with electronic media \
                      securely wiped or destroyed and physical media shredded, incinerated, \
                      or pulped, and the destruction should be performed and evidenced. \
                      Media released or discarded with recoverable account data on it \
                      exposes that data outside every control the environment applies, and \
                      without an inventory the workload cannot say which media was released \
                      or what it held.",
        domain: "ProtectAccountData",
        evaluation: "Check that media is inventoried and classified, protected in storage \
                     and transfer, and destroyed with evidence when its data is no longer \
                     needed.",
        remediation: Some(
            "Inventory and classify the media holding account data, protect it in storage \
             and transfer, and render its data unrecoverable on destruction with a record \
             of the act.",
        ),
    },
    AwsManagedRequirement {
        name: "secure-development-lifecycle-and-vulnerability-prevention",
        description: "Workloads should be designed so that the software they are built \
                      from is developed to prevent the vulnerability classes they are \
                      exposed to. The architecture should show the secure coding standards \
                      and the training behind them, and the review and testing that detect \
                      injection, broken access control, insecure data handling, insecure \
                      use of cryptography, and the other classes in scope, so that a change \
                      cannot be released while a known high-risk defect remains. Code \
                      should be reviewed before release by someone other than its author, \
                      with the review and the corrections it required recorded. Software \
                      written without these practices reintroduces the same vulnerability \
                      classes in every release, and a defect known at release time is an \
                      exposure the workload chose to ship.",
        domain: "MaintainVulnerabilityManagement",
        evaluation: "Check that secure coding standards and training exist, that review \
                     and testing cover the vulnerability classes in scope, and that a \
                     high-risk defect blocks the release.",
        remediation: Some(
            "Adopt secure coding standards with training, test for the vulnerability \
             classes in scope, and block a release that carries a known high-risk defect.",
        ),
    },
    AwsManagedRequirement {
        name: "secure-payment-software-lifecycle-and-configuration",
        description: "Workloads that use payment software should keep it at a supported, \
                      validated version configured as its vendor's guidance requires. The \
                      architecture should record each payment component and its version, \
                      the vendor guidance it is configured against, and the updates \
                      applied and tested before deployment. A component that loses \
                      validation or vendor support should be replaced, and the \
                      configuration options the vendor designates as security-relevant \
                      should be set as its guidance requires rather than left at their \
                      defaults. Payment software running past validation, or configured \
                      against no guidance at all, carries defects the vendor has already \
                      fixed for everyone else and settings the vendor never intended to be \
                      used with account data.",
        domain: "MaintainVulnerabilityManagement",
        evaluation: "Check that each payment component is at a supported, validated \
                     version configured to vendor guidance, and that losing validation \
                     triggers its replacement.",
        remediation: Some(
            "Record each payment component's version and configuration against vendor \
             guidance, keep it updated, and replace one that loses validation or support.",
        ),
    },
    AwsManagedRequirement {
        name: "secure-wireless-network-configuration-for-cde",
        description: "Workloads whose cardholder data environment is connected to or \
                      reachable from a wireless network should secure and inventory that \
                      network. The architecture should record the authorized wireless \
                      access points, replace vendor defaults — default passwords, SSIDs, \
                      and SNMP community strings among them — and require strong \
                      authentication and encryption on every wireless path. Unauthorized \
                      access points should be detected periodically and responded to, and \
                      wireless traffic reaching the environment should be restricted to the \
                      flows it needs. A wireless network is reachable from outside the \
                      premises, so a rogue or default-configured access point connected to \
                      the environment offers an attacker a path that bypasses every \
                      perimeter control the workload operates.",
        domain: "BuildAndMaintainSecureNetworks",
        evaluation: "Check that authorized wireless access points are inventoried with \
                     defaults replaced and strong authentication and encryption, that \
                     rogue access points are detected, and that wireless traffic into the \
                     environment is restricted.",
        remediation: Some(
            "Inventory the authorized access points, replace their defaults, require strong \
             authentication and encryption, scan for rogue access points, and restrict \
             wireless traffic into the environment.",
        ),
    },
    AwsManagedRequirement {
        name: "session-idle-timeout-and-re-authentication",
        description: "Workloads that offer interactive sessions should not leave them \
                      usable indefinitely. The architecture should state the idle period \
                      after which a session is terminated or locked and re-authentication \
                      is required, and should apply it to administrative and remote \
                      sessions alike. Session identifiers should be invalidated \
                      server-side rather than only hidden from the user, and a new \
                      identifier should be issued on authentication. An idle session left \
                      usable is an authenticated path into the environment available to \
                      whoever reaches the unattended screen or replays the identifier, \
                      carrying the original user's privileges and leaving the original \
                      user's name on every action.",
        domain: "ImplementStrongAccessControl",
        evaluation: "Check that an idle timeout forces re-authentication on \
                     administrative and remote sessions and that the session identifier is \
                     invalidated server-side.",
        remediation: Some(
            "Apply an idle timeout to interactive sessions, require re-authentication \
             after it, and invalidate the session server-side.",
        ),
    },
    AwsManagedRequirement {
        name: "stored-account-data-protection-and-retention",
        description: "Workloads that store payment account data should protect it with \
                      cryptography or an equivalent mechanism and hold it only while it is \
                      needed. The architecture should record each store, the protection \
                      applied to it, and the retention period with the business, legal, or \
                      regulatory justification for it. The deletion process should run when \
                      the period ends, reaching the copies held in backups and archives as \
                      well as the primary store, and a periodic search should confirm that \
                      no account data persists beyond its retention. Account data held \
                      longer than a business need justifies is exposure the workload gains \
                      nothing for, and a retention policy that stops at the primary store \
                      leaves the same data recoverable from every copy of it.",
        domain: "ProtectAccountData",
        evaluation: "Check that each store of account data records its protection, its \
                     retention period and justification, and that deletion covers backups \
                     and archives too.",
        remediation: Some(
            "Protect each store of account data, record its retention period and \
             justification, and delete the expired data from backups and archives as well.",
        ),
    },
    AwsManagedRequirement {
        name: "strong-authentication-and-credential-management",
        description: "Workloads should be designed so that users and services authenticate \
                      with strong credentials managed over their lifecycle. The \
                      architecture should state the authentication factors accepted, the \
                      strength and change requirements for secrets, and how credentials are \
                      protected in transmission and rendered unreadable in storage with \
                      strong cryptography. Initial and reset credentials should carry a \
                      unique value, be forced to change on first use, and be issued only \
                      after the requester's identity is confirmed; unused credentials \
                      should be disabled and repeated failed attempts locked out. \
                      Credentials that are weak, shared, transmitted in the clear, or never \
                      retired are how an attacker authenticates as a legitimate user and \
                      leaves the activity attributed to them.",
        domain: "ImplementStrongAccessControl",
        evaluation: "Check that the accepted factors and secret strength are stated, that \
                     credentials are protected in transit and at rest, and that initial, \
                     reset and unused credentials are handled.",
        remediation: Some(
            "Set the authentication factors and secret strength, protect credentials in \
             transit and at rest, force a change on issued credentials, and disable unused \
             ones.",
        ),
    },
    AwsManagedRequirement {
        name: "strong-cryptography-for-cardholder-data-in-transit",
        description: "Workloads that transmit account data over open, public networks \
                      should protect it with strong cryptography and trusted keys and \
                      certificates. The architecture should identify each such \
                      transmission, the protocol version and cipher suites permitted, and \
                      the certificate validation performed — that the certificate is \
                      trusted, unexpired, and issued for the name being connected to. A \
                      connection that cannot negotiate the required protection should be \
                      rejected rather than downgraded, and the account number should never \
                      be sent over an end-user messaging technology. Account data crossing \
                      an open network without strong cryptography, or over a connection \
                      that falls back to a weaker one, is readable by anyone positioned on \
                      the path, and a certificate accepted without validation makes that \
                      position easy to take.",
        domain: "ProtectAccountData",
        evaluation: "Check that every transmission of account data over a public network \
                     negotiates a permitted protocol and cipher with a validated \
                     certificate, and that weaker connections are refused.",
        remediation: Some(
            "Require a permitted protocol version and cipher suite with certificate \
             validation on every public transmission of account data, and refuse the \
             rest.",
        ),
    },
    AwsManagedRequirement {
        name: "strong-cryptography-for-pos-poi-terminal-connections",
        description: "Workloads that connect to point-of-sale and point-of-interaction \
                      terminals should protect those connections with strong cryptography \
                      appropriate to the terminal. The architecture should state how each \
                      terminal authenticates to the workload and the workload to it and the \
                      cryptography the channel negotiates, and the keys the terminal holds \
                      should have a defined injection, rotation, and retirement path, with \
                      key-encrypting keys held apart from the keys they protect. Where \
                      point-to-point encryption is used, account data should remain \
                      encrypted from the point of capture until it reaches the decryption \
                      environment. A terminal connection without mutual authentication can \
                      be impersonated at either end, and terminal keys with no rotation or \
                      retirement path stay valid for the life of the device, including \
                      after it has left the merchant's control.",
        domain: "ProtectAccountData",
        evaluation: "Check that terminal connections are mutually authenticated with strong \
                     cryptography and that terminal keys have a defined injection, \
                     rotation and retirement path.",
        remediation: Some(
            "Mutually authenticate terminal connections with strong cryptography and define \
             how terminal keys are injected, rotated and retired.",
        ),
    },
    AwsManagedRequirement {
        name: "third-party-service-provider-security-accountability",
        description: "Workloads that depend on service providers should hold each provider \
                      accountable for the security of what it operates. The architecture \
                      should record each provider, the account data and access it is \
                      given, and the requirements it has acknowledged in writing. The \
                      responsibilities should be split explicitly between the provider and \
                      the workload, requirement by requirement, with none left unassigned, \
                      and the provider's compliance status should be monitored at least \
                      annually. A provider that handles account data, or that can affect \
                      the security of the environment, carries part of the workload's own \
                      compliance whether or not anyone wrote it down. Responsibilities \
                      nobody has accepted are the ones neither party performs, and they \
                      surface as a gap only after an incident.",
        domain: "InformationSecurityPolicy",
        evaluation: "Check that each service provider is recorded with its access, its \
                     written acknowledgement, the responsibility split and its monitored \
                     compliance status.",
        remediation: Some(
            "Record each service provider's access and written acknowledgement, agree the \
             responsibility split, and monitor its compliance status.",
        ),
    },
    AwsManagedRequirement {
        name: "time-synchronization",
        description: "Workloads should be designed so that the system clocks across their \
                      components are synchronized to a common, trusted time source, \
                      allowing records to be correlated. The architecture should state the \
                      time sources used, the components permitted to change time settings, \
                      and the protection of the time service from tampering, with a \
                      component whose clock has drifted outside tolerance detected and \
                      corrected. Components should take time from a small number of \
                      designated internal sources that themselves synchronize to an \
                      accepted external reference, and changes to time settings should be \
                      logged. Records drawn from clocks that disagree cannot be placed in \
                      order, so an investigation cannot establish what happened first, and \
                      an attacker able to move a clock can move the evidence with it.",
        domain: "MonitorAndTestNetworks",
        evaluation: "Check that components synchronize to a common trusted time source, \
                     that only authorized components may change time settings, and that \
                     drift outside tolerance is detected.",
        remediation: Some(
            "Synchronize every component to a common trusted time source, restrict who may \
             change time settings, and alert on clock drift.",
        ),
    },
    AwsManagedRequirement {
        name: "unauthorized-network-access-path-detection",
        description: "Workloads should be designed to detect the network access paths that \
                      were never authorized. The architecture should show how the actual \
                      connectivity of the environment is observed and compared with the \
                      documented permitted flows, so that an unauthorized path, device, or \
                      access point is detected and the response when one is found is \
                      defined. Detection should cover paths added inside the environment as \
                      well as at its edge — a dual-homed host, a forgotten management \
                      interface, or an unapproved connection to another network. A path \
                      nobody documented is a path nobody assessed or controls, and it stays \
                      available for as long as the documented topology is trusted in place \
                      of the observed one.",
        domain: "MonitorAndTestNetworks",
        evaluation: "Check that observed connectivity is compared with the documented \
                     flows, that an unauthorized path or device is detected, and that the \
                     response is defined.",
        remediation: Some(
            "Observe the environment's actual connectivity, compare it with the documented \
             flows, and act on every path or device the documentation does not name.",
        ),
    },
    AwsManagedRequirement {
        name: "unique-user-identification-and-account-lifecycle",
        description: "Workloads should be designed so that every user is identified \
                      uniquely and each account is managed from joining to leaving. The \
                      architecture should forbid shared or generic accounts for individual \
                      activity and state how an account is requested, approved, \
                      provisioned, reviewed, and revoked, with access removed promptly when \
                      a user's role ends and inactive accounts disabled. Where a shared \
                      account is unavoidable, its use should be made attributable to an \
                      individual by other means. Activity performed under a shared or a \
                      stale account cannot be attributed to a person, which removes both \
                      the deterrent and the ability to establish who did what during an \
                      investigation.",
        domain: "ImplementStrongAccessControl",
        evaluation: "Check that each user has a unique account, that shared accounts are \
                     not used for individual activity, and that the account lifecycle ends \
                     with prompt revocation.",
        remediation: Some(
            "Give every user a unique account, remove shared accounts from individual use, \
             and revoke access promptly when a role ends.",
        ),
    },
    AwsManagedRequirement {
        name: "vulnerability-identification-and-patch-management",
        description: "Workloads should be designed so that vulnerabilities in their \
                      components are identified from authoritative sources and patched \
                      within a window set by their risk. The architecture should state the \
                      sources monitored, how a vulnerability is matched to the deployed \
                      components, the risk ranking applied, and the patch window for each \
                      rank, with critical and high-risk vulnerabilities patched soonest and \
                      the remainder within a defined period. A component that cannot be \
                      patched should be protected by other means for as long as the \
                      exposure lasts, and the ranking should reflect the component's place \
                      in the environment rather than the vendor's score alone. \
                      Vulnerabilities identified but not patched inside their window leave \
                      the environment exposed to exploits that are public, tooled, and \
                      being scanned for.",
        domain: "MaintainVulnerabilityManagement",
        evaluation: "Check that authoritative vulnerability sources are monitored and \
                     matched to deployed components, that findings are ranked, and that \
                     each is patched in its window or compensated for.",
        remediation: Some(
            "Monitor authoritative vulnerability sources, match them to the deployed \
             inventory, and patch within the window for each rank or compensate where a \
             patch is impossible.",
        ),
    },
];
