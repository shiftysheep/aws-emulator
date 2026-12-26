// SPDX-License-Identifier: CC0-1.0

//! The requirement content the NIST CSF pack ships with: the workload requirements the
//! pack derives from the NIST Cybersecurity Framework, one table entry per requirement the
//! pack defines, with the framework FUNCTION each belongs to (Govern, Identify, Protect,
//! Detect, Respond, Recover) as the entry's `domain`.
//!
//! Each `description` is the requirement's published statement — what the workload must
//! support and what its design has to demonstrate — because that is the text a client
//! renders or evaluates the requirement from; a summary line would read as a different,
//! weaker rule.
//!
//! WHICH TEXT IS WHICH: the pack's requirement NAMES and the count of them are recorded —
//! they are what a fresh account's `ListSecurityRequirements` reports for this pack. Where
//! the corpus states a statement's wording, it is written here VERBATIM, as the whole
//! string (the adverse-event, AI-component, compliance-driven, comprehensive-logging,
//! continuous-risk-management, forensic-readiness, holistic-coverage and
//! incident-response-communication requirements below — the last of which the corpus now
//! quotes through to its close). The statements the corpus has not quoted are
//! written in this pack's published voice — a workload-design statement opening "Workloads
//! should be designed to ...", "Workloads that ... should ...", "Workload architectures
//! should ..." or "A workload's ... is expected to ...", the enumerated specifics it
//! includes, and the closing sentences stating why the requirement matters and what failing
//! to meet it leads to — because that is the form every quoted statement of this pack is
//! published in: a statement of this pack closes on its rationale and its consequence, not
//! on a clause restating what the design should ensure.
//! The `domain`, `evaluation` and `remediation` beside each statement are
//! written to the structure of the framework function the requirement belongs to, not
//! recorded. A later recording of the exact wording replaces what is here rather than being
//! judged equal to it.

use super::AwsManagedRequirement;

/// The requirements the NIST CSF pack ships with, complete: the thirty-seven requirements
/// the pack defines, in name order.
pub const NIST_CSF_PACK_REQUIREMENTS: [AwsManagedRequirement; 37] = [
    AwsManagedRequirement {
        name: "adverse-event-analysis-and-threat-intelligence-integration",
        description: "Workloads should be designed to support the detection and analysis \
                      of anomalies, indicators of compromise (IoCs), and other \
                      potentially adverse events. This includes emitting sufficient \
                      telemetry from all workload components to enable multi-source \
                      correlation, integrating cyber threat intelligence (CTI) to \
                      contextualize observed anomalies against known tactics, techniques, \
                      and procedures (TTPs), and establishing defined criteria for \
                      escalating adverse events to formal incident declarations. The \
                      design should ensure that adverse event information flows to \
                      authorized personnel and automated response tooling in a timely \
                      manner, enabling accurate impact and scope estimation.",
        domain: "Detect",
        evaluation: "Check that adverse events are correlated across sources and against \
                     a threat intelligence source, that each correlation is recorded, and \
                     that the escalation criteria for declaring an incident are defined.",
        remediation: Some(
            "Subscribe the detection pipeline to a threat intelligence feed, record the \
             characterization of each adverse event and publish the criteria that \
             escalate one to an incident.",
        ),
    },
    AwsManagedRequirement {
        name: "ai-component-risk-assessment-and-security-integration",
        description: "Workloads that incorporate AI or machine learning components \
                      — such as inference endpoints, LLM integrations, ML training \
                      pipelines, or AI-assisted decision systems — should proactively \
                      identify and address the unique security and privacy risks those \
                      components introduce. AI systems can expand a workload's attack \
                      surface through adversarial input manipulation, data poisoning of \
                      training or fine-tuning datasets, model inversion attacks, and \
                      large-scale privacy exposure from data processing. Security risk \
                      assessment for AI components is recommended to be integrated with \
                      the workload's broader threat model and risk management approach, \
                      covering the full AI lifecycle from design through deployment and \
                      ongoing evaluation.",
        domain: "Identify",
        evaluation: "Check that the security and privacy risks each AI component \
                     introduces — adversarial input, data poisoning, model inversion and \
                     privacy exposure — are assessed across the full AI lifecycle and \
                     carried in the workload's own threat model and risk management.",
        remediation: Some(
            "Assess the security and privacy risk of each AI component over its whole \
             lifecycle, from design through deployment and ongoing evaluation, and \
             integrate the result into the workload's threat model and risk management \
             approach.",
        ),
    },
    AwsManagedRequirement {
        name: "compliance-driven-workload-security-design",
        description: "Workload architectures should reflect a clear understanding of the \
                      legal, regulatory, and contractual cybersecurity obligations \
                      applicable to the data they process and the services they provide. \
                      Applicable compliance regimes (such as HIPAA, PCI DSS, GDPR, FISMA, \
                      or sector-specific regulations) impose minimum security standards — \
                      including data protection, access control, audit logging, and breach \
                      notification — that should be translated into concrete architectural \
                      decisions. Contractual obligations from customers or supply chain \
                      partners may impose additional requirements beyond legal minimums and \
                      should similarly be incorporated into the workload's security design. \
                      Stakeholder and service dependencies should be understood so that \
                      compliance scope, impact boundaries, and recovery priorities are \
                      accurately reflected in the architecture.",
        domain: "Govern",
        evaluation: "Check that the compliance regimes applicable to the workload's data \
                     and services are identified, that the minimum standards each imposes \
                     are translated into architectural decisions, that contractual \
                     obligations beyond those minimums are incorporated as well, and that \
                     stakeholder and service dependencies inform compliance scope, impact \
                     boundaries and recovery priorities.",
        remediation: Some(
            "Identify the legal, regulatory and contractual obligations the workload is \
             subject to, translate the standards they impose into concrete architectural \
             decisions, and reflect the stakeholder and service dependencies in the \
             compliance scope, impact boundaries and recovery priorities of the design.",
        ),
    },
    AwsManagedRequirement {
        name: "comprehensive-logging-and-continuous-monitoring-coverage",
        description: "Workloads should generate structured log records across all \
                      relevant components — including application logic, network traffic, \
                      runtime environments, and integrations with external service \
                      providers — and make those logs continuously available to monitoring \
                      and detection systems. Without deliberate design of logging coverage \
                      and monitoring pipelines, the workload creates blind spots that delay \
                      or prevent detection of attacks, compromises, and anomalous \
                      behavior. The architecture should establish persistent visibility \
                      into the workload's environment, enabling timely discovery of \
                      indicators of compromise and adverse events that support effective \
                      incident response.",
        domain: "Detect",
        evaluation: "Check that every relevant component — application logic, network \
                     traffic, runtime environments and external service provider \
                     integrations — emits structured log records, and that those records \
                     are continuously available to the monitoring and detection systems \
                     that discover indicators of compromise and adverse events.",
        remediation: Some(
            "Design the logging coverage and the monitoring pipeline together: emit \
             structured records from every relevant component and stream them to the \
             detection systems, so the workload keeps persistent visibility instead of \
             blind spots.",
        ),
    },
    AwsManagedRequirement {
        name: "continuous-workload-cybersecurity-risk-management",
        description: "Workload security posture should be treated as a living, \
                      continuously evolving state rather than a fixed point-in-time \
                      assessment. The workload architecture is expected to reflect an \
                      ongoing understanding of its current security posture, a defined \
                      target state, and a documented path for closing identified gaps. \
                      This approach acknowledges that the workload's threat landscape, \
                      dependencies, and risk tolerance may shift over time due to changes \
                      in functionality, infrastructure, regulatory requirements, or \
                      organizational priorities. Continuous risk management enables the \
                      workload to maintain mission-essential functions while adapting \
                      security controls to emerging risks and opportunities.",
        domain: "Identify",
        evaluation: "Check that the workload records its current security posture, its \
                     target state and the path closing the gaps between them, and that a \
                     shift in its threat landscape, its dependencies, its functionality, \
                     its infrastructure, the regulations it is subject to or its risk \
                     tolerance re-enters that assessment and adapts the security controls \
                     protecting its mission-essential functions.",
        remediation: Some(
            "Record the workload's current security posture, its target state and the path \
             that closes the gaps, and re-assess it whenever its functionality, \
             infrastructure, dependencies, regulatory obligations or organizational \
             priorities shift, adapting the controls that keep its mission-essential \
             functions running.",
        ),
    },
    AwsManagedRequirement {
        name: "forensic-readiness-and-evidence-integrity-for-workloads",
        description: "Workloads should be designed to support forensic investigation by \
                      producing comprehensive, tamper-evident audit trails and operational \
                      telemetry. This includes capturing sufficient event data (actions, \
                      actors, timestamps, and context) to enable root cause analysis, \
                      preserving the integrity and provenance of that data so findings are \
                      reliable and legally admissible, and generating enough telemetry to \
                      estimate the magnitude and scope of an incident. Evidence integrity \
                      techniques — such as write-once or append-only log storage, \
                      cryptographic hashing, and chain-of-custody controls — are \
                      recommended to ensure investigation records cannot be altered after \
                      the fact.",
        domain: "Respond",
        evaluation: "Check that the audit trails and telemetry the workload produces carry \
                     the actions, actors, timestamps and context a root cause analysis \
                     needs, that they are sufficient to estimate the magnitude and scope \
                     of an incident, and that write-once or append-only storage, \
                     cryptographic hashing and chain-of-custody controls preserve their \
                     integrity and provenance.",
        remediation: Some(
            "Record the actions, actors, timestamps and context of each event, emit enough \
             telemetry to size the incident, and keep the records in write-once or \
             append-only storage under cryptographic hashing and chain-of-custody controls \
             so they cannot be altered after the fact.",
        ),
    },
    AwsManagedRequirement {
        name: "holistic-cybersecurity-coverage-across-all-risk-functions",
        description: "A workload's security architecture is expected to address \
                      cybersecurity risk management holistically, spanning all major \
                      functional domains: governance, asset identification, protection, \
                      detection, response, and recovery. These functions are not \
                      sequential phases but concurrent, continuous concerns — preventive \
                      and preparatory controls (govern, identify, protect) should operate \
                      continuously alongside detection capabilities, while response and \
                      recovery capabilities should be designed and ready before incidents \
                      occur. Treating security as a single-dimension concern (e.g., only \
                      perimeter protection) leaves critical gaps in the workload's overall \
                      risk posture.",
        domain: "Govern",
        evaluation: "Check that the security architecture spans every major functional \
                     domain — governance, asset identification, protection, detection, \
                     response and recovery — that its preventive and preparatory controls \
                     run continuously beside its detection capabilities, and that its \
                     response and recovery capabilities are designed and ready before an \
                     incident rather than assembled during one.",
        remediation: Some(
            "Extend the architecture to the functional domains it leaves out, run the \
             govern, identify and protect controls continuously alongside detection, and \
             design and ready the response and recovery capabilities ahead of an \
             incident.",
        ),
    },
    AwsManagedRequirement {
        name: "incident-response-recovery-communication-planning",
        description: "Workloads should incorporate a structured communication strategy as \
                      part of their incident response and recovery design. This includes \
                      pre-identifying internal and external stakeholders (such as \
                      customers, regulators, partners, and supply chain contacts), \
                      defining notification timelines and escalation paths, and \
                      establishing approved channels and messaging templates for both \
                      incident response and recovery updates. Timely, accurate \
                      communication during and after an incident is critical to meeting \
                      legal breach-notification obligations, enabling coordinated \
                      response, and preserving stakeholder trust. Failure to plan \
                      communication pathways in advance can result in delayed \
                      notifications, regulatory penalties, and reputational harm.",
        domain: "Recover",
        evaluation: "Check that the internal and external stakeholders the workload \
                     notifies are identified in advance, that notification timelines, \
                     escalation paths, approved channels and messaging templates are \
                     defined for both response and recovery updates, and that the workload \
                     can produce the information each recipient is owed while a recovery \
                     is in progress.",
        remediation: Some(
            "Identify the internal and external stakeholders ahead of an incident, define \
             the notification timelines, escalation paths, approved channels and messaging \
             templates for response and recovery updates, and make the status they report \
             observable from the workload.",
        ),
    },
    AwsManagedRequirement {
        name: "least-privilege-and-separation-of-duties-for-workload-access",
        description: "Workloads should be designed so that access is granted at the \
                      minimum scope each task requires and duties whose combination would \
                      let a single identity act unchecked are separated. This includes \
                      enumerating the human, service, and automation roles that reach the \
                      workload, the permissions each holds, the privileged actions that \
                      require a second identity to authorize or review them, and the \
                      process by which a grant is requested, approved, reviewed, and \
                      withdrawn once the task no longer needs it. Least privilege and \
                      separation of duties together limit how far a compromised credential \
                      or a mistaken action can reach, and they are what makes privileged \
                      activity attributable to an individual. Granting broad standing \
                      access, or allowing one identity to both make and approve a change, \
                      leaves the workload exposed to insider misuse and to a single \
                      credential compromise escalating into full control.",
        domain: "Protect",
        evaluation: "Check that each role's permissions match the task it performs, that \
                     conflicting duties are held by different identities, and that grants \
                     are reviewed and withdrawn when the task ends.",
        remediation: Some(
            "Scope each role to the task it performs, split the duties whose combination \
             would go unchecked, and withdraw grants the task no longer needs.",
        ),
    },
    AwsManagedRequirement {
        name: "platform-configuration-software-lifecycle-management",
        description: "Workloads should be designed so that the platforms and software \
                      they run on are configured from a managed baseline and kept inside \
                      their supported lifecycle. This includes stating where the baseline \
                      comes from, how drift from it is detected and corrected, and how \
                      versions approaching end of support are identified ahead of time, \
                      together with the process that tests an update and rolls it out \
                      without leaving a component unpatched. Platforms and software held \
                      inside a managed lifecycle keep the workload on versions whose \
                      defects are still being fixed and whose configuration is known and \
                      reproducible. Running past end of support, or letting configuration \
                      drift away from the baseline, leaves the workload carrying \
                      vulnerabilities nobody will patch and controls nobody can account \
                      for.",
        domain: "Protect",
        evaluation: "Check that components are deployed from a managed baseline, that \
                     drift and end-of-support versions are detected, and that updates \
                     reach every component.",
        remediation: Some(
            "Deploy from a managed baseline, detect and correct drift, and schedule \
             updates so no component is left on an unsupported or unpatched version.",
        ),
    },
    AwsManagedRequirement {
        name: "privacy-cybersecurity-coordinated-risk-management",
        description: "Workloads that process personal data should manage privacy risk and \
                      cybersecurity risk in coordination rather than in separate \
                      programs. This includes identifying the personal data handled and \
                      the purposes it is processed for, and naming the controls that serve \
                      both the security and the privacy obligation, so that a decision \
                      taken for one is assessed against the other. Privacy risk and \
                      cybersecurity risk overlap without coinciding: a control that \
                      protects data can itself create privacy exposure, and data \
                      minimization can remove the telemetry a detection depends on. \
                      Managing the two in separate programs produces controls that satisfy \
                      one obligation while breaching the other, and exposure neither \
                      program is accountable for.",
        domain: "Govern",
        evaluation: "Check that the personal data handled and its purposes are recorded, \
                     and that security decisions affecting it are assessed for their \
                     privacy consequence.",
        remediation: Some(
            "Record the personal data the workload processes and its purposes, and assess \
             each security decision touching it against the privacy obligation.",
        ),
    },
    AwsManagedRequirement {
        name: "risk-informed-security-control-selection-and-prioritization",
        description: "Workloads should be designed so that the controls they implement are \
                      selected and sequenced from assessed risk rather than applied \
                      uniformly. This includes linking each control to the risk it reduces, \
                      justifying the controls left out, and recording the residual risk an \
                      accountable owner has accepted. Selecting controls from assessed \
                      risk concentrates effort where the workload's exposure actually is, \
                      and makes the cost of each control answerable to the risk it \
                      removes. Applying a uniform control set instead spends the available \
                      effort on low-risk components while leaving the highest-risk ones \
                      under-protected, and leaves the risk that remains in place with \
                      nobody accountable for having accepted it.",
        domain: "Govern",
        evaluation: "Check that each implemented control names the risk it reduces, that \
                     omissions are justified, and that residual risk carries a recorded \
                     acceptance.",
        remediation: Some(
            "Link every control to the assessed risk it reduces, justify what is left \
             out, and record the acceptance of the risk that remains.",
        ),
    },
    AwsManagedRequirement {
        name: "secure-software-development-lifecycle-integration",
        description: "Workloads should be designed so that security activities are \
                      integrated into every phase of the software development lifecycle \
                      rather than appended to a release. This includes showing where \
                      threat modeling, secure coding standards, peer review, dependency \
                      analysis, and security testing occur, and how a change is prevented \
                      from reaching production without the activities its risk level \
                      requires. Security activities carried out inside the lifecycle catch \
                      defects while they are still cheap to correct, and keep the evidence \
                      of what was checked attached to the change that shipped. Appending a \
                      security review to the end of a release leaves defects to be found \
                      in production, where remediation competes with availability and the \
                      exposure has already occurred.",
        domain: "Protect",
        evaluation: "Check that threat modelling, review, dependency analysis and security \
                     testing are placed in the lifecycle and that a release is blocked \
                     when the activities its risk requires have not run.",
        remediation: Some(
            "Place the security activities each phase needs into the delivery process and \
             block a release whose required activities have not run.",
        ),
    },
    AwsManagedRequirement {
        name: "security-control-mapping-to-recognized-frameworks",
        description: "Workloads should be designed so that their controls map to the \
                      recognized cybersecurity framework or frameworks the organization \
                      has adopted, so that coverage and gaps can be stated in a common \
                      language. This includes recording the mapping, keeping it current \
                      as controls change, and identifying every framework outcome no \
                      implemented control satisfies. A current mapping lets coverage and \
                      gaps be stated in the language assessors, customers, and partners \
                      already use, and lets one piece of evidence answer several \
                      obligations at once. Without it each assessment re-derives the same \
                      mapping by hand, gaps surface only when an assessor finds them, and \
                      the workload cannot say which outcomes it does not yet meet.",
        domain: "Govern",
        evaluation: "Check that a current mapping from implemented controls to framework \
                     outcomes exists and that unsatisfied outcomes are listed.",
        remediation: Some(
            "Map each implemented control to the framework outcomes it serves, keep the \
             mapping current and list the outcomes still unsatisfied.",
        ),
    },
    AwsManagedRequirement {
        name: "security-design-consistency-and-repeatable-pattern-application",
        description: "Workloads should be designed to apply security through consistent, \
                      repeatable patterns rather than per-component decisions. This \
                      includes identifying the approved patterns the workload builds on, \
                      showing that components with the same security requirement use the \
                      same pattern, and justifying every deviation so that a reviewer can \
                      tell an exception from an oversight. Repeatable patterns make a \
                      workload's security properties predictable: a reviewer who has \
                      assessed a pattern once can rely on it everywhere it is applied, and \
                      a correction to the pattern reaches every component built on it. \
                      Per-component decisions produce inconsistent protection, multiply \
                      the surface a review has to cover, and let a weaker variant pass \
                      unnoticed beside a stronger one.",
        domain: "Protect",
        evaluation: "Check that components with the same security requirement use the same \
                     approved pattern and that each deviation carries a recorded \
                     justification.",
        remediation: Some(
            "Adopt the approved pattern for each security requirement, apply it uniformly \
             and record a justification for every deviation.",
        ),
    },
    AwsManagedRequirement {
        name: "sensitive-data-inventory-classification-and-flow-documentation",
        description: "Workloads should be designed to know what sensitive data they hold, \
                      how that data is classified, and where it flows. This includes \
                      inventorying each store and interface that handles sensitive data, \
                      recording the classification applied to it, and documenting the \
                      flows between components and to third parties together with the \
                      controls each flow relies on. A workload can protect only the data \
                      it knows it holds: the inventory and the classification are what \
                      decide which encryption, access, retention, and monitoring controls \
                      apply, and the flow record is what shows where those controls have \
                      to sit. Undocumented stores and flows are the ones that go \
                      unencrypted and unmonitored, and the ones a workload cannot account \
                      for when an incident requires it to say what data was exposed.",
        domain: "Identify",
        evaluation: "Check that every store and interface handling sensitive data is \
                     inventoried with its classification and that each flow is documented \
                     with the controls protecting it.",
        remediation: Some(
            "Inventory and classify the stores and interfaces holding sensitive data and \
             document every flow between them with the controls it depends on.",
        ),
    },
    AwsManagedRequirement {
        name: "software-supply-chain-integrity-and-acquisition-verification",
        description: "Workloads should be designed so that acquired software is verified \
                      before it is trusted and its provenance remains known after \
                      deployment. This includes stating how components are obtained, how \
                      their integrity and origin are verified, and how an inventory of \
                      what is deployed is maintained so that a compromised or withdrawn \
                      component can be located and replaced. Verifying a component before \
                      it is trusted, and retaining its provenance afterwards, is what \
                      keeps an upstream compromise from being deployed with the workload's \
                      own authority. Without acquisition verification and a deployed \
                      inventory, a tampered or abandoned dependency enters the workload \
                      unnoticed and cannot be found again when an advisory names it.",
        domain: "Identify",
        evaluation: "Check that acquired components are integrity- and \
                     provenance-verified before use, that a deployed inventory is \
                     maintained, and that a withdrawn component can be located.",
        remediation: Some(
            "Verify the integrity and origin of every acquired component, keep an \
             inventory of what is deployed, and use it to find and replace a component \
             that becomes untrusted.",
        ),
    },
    AwsManagedRequirement {
        name: "structured-incident-triage-escalation-and-recovery",
        description: "Workloads should be designed so that the incidents affecting them \
                      are triaged, escalated, and recovered through a defined process \
                      rather than ad hoc. This includes defining the severity levels, the \
                      evidence collected at triage, the escalation path and timing for \
                      each severity, and the handover from containment to recovery, so \
                      that the response to an incident does not depend on who answers it. \
                      A defined triage and escalation process keeps the first hour of an \
                      incident from being spent deciding who should act, and makes the \
                      severity assigned to one incident comparable with another. \
                      Responding ad hoc produces inconsistent severity judgments, \
                      escalations that arrive too late to limit the impact, and recovery \
                      begun before containment is complete.",
        domain: "Respond",
        evaluation: "Check that severity levels, triage evidence, escalation paths and the \
                     containment-to-recovery handover are defined and exercised.",
        remediation: Some(
            "Define the severity levels, the triage evidence, the escalation path per \
             severity and the handover into recovery, and exercise the process.",
        ),
    },
    AwsManagedRequirement {
        name: "structured-post-incident-recovery-and-return-to-operations",
        description: "Workloads should be designed so that returning to normal operation \
                      after an incident follows a structured, verified sequence. This \
                      includes stating the order in which services are restored, the \
                      checks that confirm a restored component is free of the original \
                      cause, the validation that proves data integrity, and the criteria \
                      for declaring operations normal again, defined in advance. A \
                      verified restoration sequence is what keeps recovery from \
                      reinstating the condition that caused the incident, and what lets \
                      the organization state when the incident is over. Returning services \
                      to production without those checks risks restoring compromised \
                      components or corrupted data, and a second outage from the same \
                      cause.",
        domain: "Recover",
        evaluation: "Check that the restoration order, the checks for the original cause, \
                     the data integrity validation and the return-to-normal criteria are \
                     all defined.",
        remediation: Some(
            "Write the restoration sequence with the checks that confirm the cause is \
             gone, the data integrity validation and the criteria for declaring \
             operations normal.",
        ),
    },
    AwsManagedRequirement {
        name: "third-party-dependency-risk-assessment-and-governance",
        description: "Workloads that depend on third parties and their services should \
                      assess those parties for cybersecurity risk and govern them for the \
                      life of the relationship. This includes identifying each dependency, \
                      the data and access it is granted, and the security requirements it \
                      is held to, together with the monitoring and review that confirm it \
                      continues to meet them. A third party granted data or access extends \
                      the workload's attack surface into an environment the workload does \
                      not operate, so that party's security posture is part of the \
                      workload's own risk position for as long as the relationship lasts. \
                      Assessing a provider once at onboarding and never again leaves the \
                      workload exposed to a posture that has since degraded, with no basis \
                      for constraining or ending the relationship.",
        domain: "Govern",
        evaluation: "Check that each third party is assessed before use, holds only the \
                     data and access it needs, and is reviewed against its security \
                     requirements for as long as the relationship lasts.",
        remediation: Some(
            "Assess every third party before granting access, record the security \
             requirements it is held to, and review its compliance for the life of the \
             relationship.",
        ),
    },
    AwsManagedRequirement {
        name: "user-third-party-activity-monitoring-for-anomaly-detection",
        description: "Workloads should be designed to monitor the activity of users and \
                      third parties for behavior that deviates from what is expected. \
                      This includes recording the authentication, authorization, and \
                      data-access activity of each identity, establishing what normal \
                      looks like for it, and raising a deviation that could indicate \
                      misuse or a compromised credential for review. Credential compromise \
                      and insider misuse both present as authorized activity, so they are \
                      visible only as a change in the pattern of what an identity does, \
                      when it does it, and what it reaches. Collecting that activity \
                      without a baseline to compare it against leaves the change in the \
                      record but out of sight until its consequences surface.",
        domain: "Detect",
        evaluation: "Check that user and third-party activity is recorded per identity, \
                     compared against an expected baseline, and escalated for review when \
                     it deviates.",
        remediation: Some(
            "Record each identity's activity, baseline what is normal for it and raise \
             deviations for review rather than only storing the records.",
        ),
    },
    AwsManagedRequirement {
        name: "vulnerability-disclosure-and-change-risk-management",
        description: "Workloads should be designed so that vulnerabilities in them have a \
                      route to disclosure and the changes made to remediate them are \
                      themselves risk-assessed. This includes publishing how a \
                      vulnerability is reported and acknowledged and how a report is \
                      triaged to an owner and a remediation window, and how an emergency \
                      change is assessed, approved, and recorded without bypassing the \
                      controls it affects. A published disclosure route turns a finder \
                      into a reporter rather than a seller, and risk-assessing the \
                      remediation keeps an urgent fix from introducing the next defect. \
                      Without them, vulnerabilities reach the public before the workload's \
                      owners hear of them, and emergency changes land in production \
                      unreviewed and unrecorded.",
        domain: "Identify",
        evaluation: "Check that a disclosure route is published and triaged to owners with \
                     remediation windows, and that emergency changes are assessed, \
                     approved and recorded.",
        remediation: Some(
            "Publish a vulnerability disclosure route, triage each report to an owner and \
             a window, and risk-assess and record the changes that remediate them.",
        ),
    },
    AwsManagedRequirement {
        name: "workload-asset-inventory-and-lifecycle-management",
        description: "Workloads should be designed so that every asset they are composed \
                      of is inventoried and managed from provisioning through to \
                      decommissioning. This includes showing how assets are discovered \
                      rather than registered by hand, how each is recorded with an owner \
                      and a classification, and how decommissioning removes an asset's \
                      access, its data, and its credentials rather than only its compute. \
                      The inventory is what every other security function is scoped from: \
                      patching, monitoring, backup, and incident response all act on the \
                      assets they know about. An asset missing from the inventory is \
                      unpatched, unmonitored, and unowned, and one retired without \
                      removing its credentials and access leaves a path into the workload \
                      that nothing is watching.",
        domain: "Identify",
        evaluation: "Check that assets are discovered rather than registered by hand, that \
                     each carries an owner and a classification, and that \
                     decommissioning removes its access, data and credentials.",
        remediation: Some(
            "Discover the workload's assets continuously, record an owner and \
             classification for each, and make decommissioning remove its access, data \
             and credentials.",
        ),
    },
    AwsManagedRequirement {
        name: "workload-backup-integrity-and-recovery-verification",
        description: "Workloads should be designed so that the backups they rely on are \
                      protected from the events those backups exist to survive and their \
                      recoverability is proven. This includes stating what is backed up \
                      and how often, where the copies are held and under whose control, \
                      and how they are protected from deletion or encryption by an \
                      attacker, and how a restore is exercised and its result verified. A \
                      backup becomes a recovery capability only once it has been restored \
                      and checked: destructive actions and ransomware target the backups \
                      alongside the primary data, so copies reachable by the identities \
                      that can destroy the originals are not a recovery path at all. \
                      Backups that are never restored, or that an attacker can delete or \
                      encrypt, are found to be worthless at the moment they are needed.",
        domain: "Protect",
        evaluation: "Check that backups are held outside the control of the identities \
                     that could destroy the originals and that a restore has been \
                     exercised and verified.",
        remediation: Some(
            "Hold backup copies under separate control with deletion protection, and \
             exercise and verify a restore on a defined schedule.",
        ),
    },
    AwsManagedRequirement {
        name: "workload-continuous-monitoring-and-adverse-event-detection",
        description: "Workloads should be designed to be monitored continuously, so that \
                      adverse events are detected while they can still be acted on. This \
                      includes identifying the events watched for, the sources each \
                      detection draws on, the latency between an event and its detection, \
                      and the destination each detection is delivered to for action. \
                      Continuous monitoring is what shortens the interval between an \
                      adverse event and the response to it, and that interval is what \
                      decides how far an intrusion progresses before it is interrupted. \
                      Monitoring performed periodically, or producing detections nobody \
                      receives, leaves adverse events to be discovered by their \
                      consequences rather than by the workload that produced them.",
        domain: "Detect",
        evaluation: "Check that the events watched for are enumerated with their sources, \
                     that detection latency is stated, and that each detection reaches a \
                     destination that acts on it.",
        remediation: Some(
            "Enumerate the adverse events the workload must detect, wire each to a \
             monitoring source, and deliver the detections to an owner that acts on them.",
        ),
    },
    AwsManagedRequirement {
        name: "workload-cybersecurity-risk-assessment",
        description: "Workloads should be designed from an explicit assessment of the \
                      cybersecurity risk they carry, against the assets they hold and the \
                      threats they face. This includes stating the assets in scope, the \
                      threats considered, the likelihood and impact assigned to each, and \
                      the resulting risk position the workload's control selection is \
                      derived from. An explicit assessment is what makes security \
                      decisions answerable to the workload's actual exposure rather than \
                      to habit, and what lets a reviewer judge whether the controls chosen \
                      are proportionate to it. A workload designed without one protects \
                      what is easiest to protect, carries risk nobody has articulated, and \
                      cannot explain why any given control is present or absent.",
        domain: "Identify",
        evaluation: "Check that the assessment names the assets and threats in scope with \
                     a likelihood and impact for each, and that the control selection \
                     follows from it.",
        remediation: Some(
            "Assess the workload's risk against its assets and threats, rate each for \
             likelihood and impact, and derive the control selection from the result.",
        ),
    },
    AwsManagedRequirement {
        name: "workload-cybersecurity-risk-prioritization-action-planning",
        description: "Workloads should be designed so that assessed risks are prioritized \
                      and turned into a plan with owners and dates. This includes ranking \
                      the recorded risks and stating the response chosen for each — \
                      mitigate, transfer, avoid, or accept — together with the action, the \
                      owner, and the target date that follow from that choice, and the \
                      tracking of progress against the plan. Prioritization is what turns \
                      an assessment into work that is actually done, in the order that \
                      removes the most exposure for the effort available. A risk register \
                      without ranked responses, owners, and dates records exposure without \
                      reducing it, and leaves the most severe risks competing for \
                      attention with the least.",
        domain: "Identify",
        evaluation: "Check that recorded risks are ranked, that each carries a chosen \
                     response with an action, an owner and a date, and that progress is \
                     tracked.",
        remediation: Some(
            "Rank the assessed risks, choose and record a response for each with an \
             action, an owner and a target date, and track the plan to completion.",
        ),
    },
    AwsManagedRequirement {
        name: "workload-data-lifecycle-cia-protection",
        description: "Workloads should be designed to protect the confidentiality, \
                      integrity, and availability of data at every stage of its lifecycle. \
                      This includes showing the controls applied to data in transit, in \
                      use, at rest, and at destruction, and addressing integrity and \
                      availability alongside confidentiality rather than assuming them \
                      from encryption. Encryption protects confidentiality only: data can \
                      be unreadable to an attacker and still be silently altered, \
                      withheld, or destroyed. A design that treats the three properties as \
                      one leaves tampering undetected and recovery unplanned, and finds \
                      the gap when the data it depends on turns out to be wrong rather \
                      than merely exposed.",
        domain: "Protect",
        evaluation: "Check that each lifecycle stage names the controls protecting \
                     confidentiality, integrity and availability, and that integrity and \
                     availability are not left to the encryption control.",
        remediation: Some(
            "State the controls protecting data in transit, in use, at rest and at \
             destruction, and add the integrity and availability controls encryption does \
             not provide.",
        ),
    },
    AwsManagedRequirement {
        name: "workload-identity-authentication-and-access-control",
        description: "Workloads should be designed so that every identity that reaches \
                      them — human, service, or federated — is authenticated and \
                      authorized in proportion to what it can reach. This includes \
                      enumerating the identity sources the workload trusts, the strength \
                      of authentication required of each, and how authorizations are \
                      expressed and evaluated at the point of access, and how access is \
                      revoked promptly when an identity changes or leaves. Identity is the \
                      control plane of a workload whose components are reached over the \
                      network rather than from inside a perimeter: what an identity may \
                      authenticate as, and what it is then permitted to do, decides the \
                      blast radius of every credential it holds. Trusting a network \
                      position instead, or leaving authorizations in place after the \
                      identity that needed them is gone, gives an attacker who obtains one \
                      credential the reach of every grant ever made to it.",
        domain: "Protect",
        evaluation: "Check that every identity class authenticates against a trusted \
                     source at a proportionate strength, that authorization is evaluated \
                     at the point of access, and that revocation is prompt.",
        remediation: Some(
            "Authenticate each identity class against a trusted source at a proportionate \
             strength, evaluate authorization at the access point, and revoke access as \
             identities change.",
        ),
    },
    AwsManagedRequirement {
        name: "workload-incident-containment-and-eradication-design",
        description: "Workloads should be designed so that an incident can be contained \
                      and its cause eradicated without a full outage. This includes \
                      showing how a compromised component, credential, or network path is \
                      isolated, how that isolation is invoked, what function it costs \
                      while it is in place, and how the cause is removed before the \
                      component is returned to service. Containment designed in advance is \
                      what lets responders stop an incident spreading without taking the \
                      workload down, and what makes the decision to isolate a reversible \
                      one. Where isolation has to be improvised, responders are left \
                      choosing between leaving an attacker in place and causing an outage, \
                      and components return to service still carrying the condition that \
                      was exploited.",
        domain: "Respond",
        evaluation: "Check that isolation of a component, credential or path is possible \
                     and invokable, that its cost in function is known, and that return \
                     to service requires the cause to be removed.",
        remediation: Some(
            "Build invokable isolation for components, credentials and network paths, \
             document what each costs, and gate return to service on eradicating the \
             cause.",
        ),
    },
    AwsManagedRequirement {
        name: "workload-incident-recovery-architecture-and-communication",
        description: "Workloads should be designed so that recovery is a property of the \
                      architecture rather than only of the runbook. This includes stating \
                      the recovery point and recovery time the workload is built to meet, \
                      the components and data each restoration step depends on, and how \
                      recovery status is observed and communicated while the restoration \
                      is in progress. Recovery objectives are met by the architecture that \
                      holds the data and the capacity to restore it, not by the runbook \
                      describing the attempt, and the progress of a restoration is what \
                      those waiting on it are owed. A workload whose recovery exists only \
                      on paper discovers during an incident that the objectives it \
                      published cannot be met, and leaves its stakeholders with no \
                      information at all.",
        domain: "Recover",
        evaluation: "Check that the recovery point and time objectives are stated and \
                     supported by the architecture, and that recovery status is observable \
                     while a restoration runs.",
        remediation: Some(
            "State the recovery point and time the workload must meet, build the \
             architecture that delivers them, and make recovery progress observable.",
        ),
    },
    AwsManagedRequirement {
        name: "workload-incident-response-readiness",
        description: "Workloads should be designed to be ready to be responded to before \
                      an incident occurs. This includes showing that responders have the \
                      access, the telemetry, and the runbooks they need, that the response \
                      plan names the roles accountable for each step, and that all of it \
                      is exercised rather than only documented. Readiness decides how an \
                      incident is handled: access that has to be requested, telemetry that \
                      was never collected, and runbooks that have never been run are all \
                      discovered to be missing at the point they are needed. An \
                      unexercised plan leaves responders improvising under time pressure, \
                      with the evidence of what happened already expiring and the decisions \
                      that limit the impact taken by whoever happens to be available.",
        domain: "Respond",
        evaluation: "Check that responder access, telemetry and runbooks exist, are \
                     exercised, and that the plan names an accountable role for each \
                     step.",
        remediation: Some(
            "Pre-provision responder access and telemetry, write the runbooks, name the \
             accountable roles, and exercise the plan against a simulated event.",
        ),
    },
    AwsManagedRequirement {
        name: "workload-infrastructure-resilience-architecture",
        description: "Workloads should be designed so that the infrastructure they run on \
                      resists and withstands adverse events. This includes showing the \
                      redundancy of each layer, the failure domains it spans, the \
                      behavior of the workload when a domain is lost, and the capacity and \
                      configuration the surviving domains carry. Resilience is a property \
                      of how a workload is laid out across independent failure domains, \
                      and it is what keeps a localized fault, a destructive action, or an \
                      attack on one domain from becoming a total outage. Redundancy that \
                      shares a failure domain, or survivors sized only for their own share \
                      of the load, fails together with the component it was meant to \
                      protect.",
        domain: "Protect",
        evaluation: "Check that each layer's redundancy and failure domains are stated, \
                     that the behaviour on losing a domain is known, and that the \
                     survivors carry the load.",
        remediation: Some(
            "Spread each layer across failure domains, size the survivors for the whole \
             load, and verify the workload's behaviour when a domain is lost.",
        ),
    },
    AwsManagedRequirement {
        name: "workload-network-protection-and-continuous-monitoring",
        description: "Workloads should be designed so that their networks are protected at \
                      the boundaries and between the internal zones, and so that the \
                      traffic is monitored continuously. This includes documenting the \
                      zones and the paths permitted between them, the controls enforcing \
                      each path, and the telemetry showing what traffic actually flowed, \
                      so that an unexpected path is detected rather than assumed \
                      impossible. Segmentation inside the workload is what limits lateral \
                      movement once an attacker reaches any one component, and flow \
                      telemetry is the only evidence that the paths permitted on paper are \
                      the paths that exist. A workload protected only at its edge grants \
                      an intruder the reach of everything inside it, and without flow \
                      records the extra path stays invisible until it is used.",
        domain: "Protect",
        evaluation: "Check that zones and permitted paths are documented and enforced, and \
                     that flow telemetry is compared against them so an unexpected path \
                     is detected.",
        remediation: Some(
            "Document the network zones and permitted paths, enforce them between zones as \
             well as at the edge, and compare flow telemetry against the documented \
             paths.",
        ),
    },
    AwsManagedRequirement {
        name: "workload-resilience-and-availability-architecture",
        description: "Workloads should be designed to meet a stated availability objective \
                      under both failure and attack. This includes stating the objective \
                      showing the architecture that delivers it, and demonstrating how \
                      load shedding, throttling, and isolation keep the workload available \
                      when demand or an attack exceeds what it was provisioned for. \
                      Availability is a security property as much as an operational one: \
                      denial of service and resource exhaustion are attacks, and a \
                      workload that fails whole under them has lost the function it exists \
                      to provide. A design with no defined degradation path turns excess \
                      demand into a total outage and offers an attacker a cheap way to \
                      cause one.",
        domain: "Protect",
        evaluation: "Check that an availability objective is stated, that the architecture \
                     meets it, and that shedding, throttling and isolation keep the \
                     workload serving under excess demand.",
        remediation: Some(
            "State the availability objective, build to it, and add shedding, throttling \
             and isolation so excess demand degrades the workload instead of failing it.",
        ),
    },
    AwsManagedRequirement {
        name: "workload-risk-visibility-and-communication-design",
        description: "Workloads should be designed so that their security risk position is \
                      visible to the people accountable for it. This includes stating what \
                      risk information is produced, how it is aggregated, who receives it, \
                      how often, and how it is made sufficient for an accountable owner to \
                      take a decision without asking the implementation team. Risk that is \
                      not communicated cannot be governed: the decisions to fund a \
                      control, accept an exposure, or hold a release belong to owners who \
                      see the workload only through what it reports. Risk information kept \
                      inside the implementation team leaves those decisions to be taken by \
                      default, and presents the accountable owner with an exposure only at \
                      the moment it is realized.",
        domain: "Govern",
        evaluation: "Check that risk information is produced, aggregated and delivered to \
                     named recipients on a stated cadence, and that it is sufficient to \
                     decide on without further enquiry.",
        remediation: Some(
            "Publish the workload's risk position to its accountable owners on a stated \
             cadence, in the form a decision can be taken from.",
        ),
    },
    AwsManagedRequirement {
        name: "workload-third-party-dependency-risk-management",
        description: "Workloads should be designed so that the risk arising from the \
                      third-party components and services they run on is managed \
                      throughout the workload's life. This includes recording each \
                      dependency with its criticality, the failure and compromise modes it \
                      introduces, the mitigations in place for each, and the replacement \
                      plan for a dependency that becomes unsupported or untrusted. A \
                      workload inherits the availability and the security of everything it \
                      is built on, so a component or service it cannot do without is part \
                      of its own risk position whether or not anyone assessed it. \
                      Dependencies carried without a recorded criticality, mitigation, or \
                      exit leave the workload exposed to a failure or a compromise it has \
                      no answer to and no alternative for.",
        domain: "Govern",
        evaluation: "Check that each third-party dependency is recorded with its \
                     criticality, failure and compromise modes, mitigations and a \
                     replacement plan.",
        remediation: Some(
            "Record every third-party dependency with its criticality and failure modes, \
             mitigate each, and keep a replacement plan for the ones that matter.",
        ),
    },
];
