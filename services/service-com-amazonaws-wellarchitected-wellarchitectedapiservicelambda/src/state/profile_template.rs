// SPDX-License-Identifier: CC0-1.0

//! The ONE profile template this emulator publishes, and the lookup every operation that
//! reports a profile question goes through.
//!
//! "Get profile template" (`smithy_query(query="operation",
//! operation="GetProfileTemplate")`) answers a single `ProfileTemplate` and takes no input
//! at all (`GetProfileTemplateInput` declares no member), so the template is SERVICE-level
//! published content: there is one of it per service, every caller reads the same one, and
//! nothing a caller does revises it. It is the catalog a client reads to discover the
//! `QuestionId`s and `ChoiceId`s that `CreateProfile`/`UpdateProfile`'s
//! `ProfileQuestionUpdate$QuestionId` and `$SelectedChoiceIds` name, and the one place the
//! text of a profile question is decided: a stored profile records WHICH question it
//! answers and the choices selected for it, while what that question SAYS — its title, its
//! description, the choices it offers and how many of them may be selected — is read off
//! here ([`profile_template_question`], which
//! [`super::ProfileRecord::profile_questions`] reports a profile's answers through — one row
//! per question that profile has answered, and none for a question it has not). One
//! table, so the template a client reads and the question text a profile reports cannot
//! disagree.
//!
//! ## Where the content comes from
//!
//! A profile "records your business priorities" so that a review can be prioritized
//! against them, which is what the modelled `Profile`/`ProfileTemplate` pair expresses;
//! the QUESTIONS that template asks are template CONTENT, which neither the Smithy model
//! nor the service docs publish in a machine-readable form.
//!
//! The published QUESTION and CHOICE IDS are the ones the service publishes, because they
//! are the API's vocabulary: `ProfileQuestionUpdate$QuestionId` and `$SelectedChoiceIds`
//! name them, so a client built against the published template sends exactly these and an id
//! of this emulator's own would refuse a request the service accepts. The ORDER of the rows
//! is published too — a profile reports the questions it answers in it
//! ([`super::ProfileRecord::profile_questions`]) — as is the text of the questions this
//! emulator carries the published wording of: the organization's cloud-adoption phase and
//! the phases of the AWS Cloud Adoption Framework it offers, the question about the business
//! value the workloads represent together with the kinds of value it offers, and the
//! question about the lifecycle phase those workloads are at. A question's remaining text
//! (its description, and the titles and descriptions of the choices whose published prose
//! this emulator does not carry) is this emulator's own, exactly as the lens question sets in
//! [`super::official_lenses`] are. Every value sits inside the bounds the modelled
//! shapes publish — `ProfileTemplate$TemplateName` is a `ProfileName`
//! (`@length(3, 100)`), `ProfileTemplateQuestion$QuestionId` `@length(1, 128)`,
//! `$QuestionTitle` `@length(1, 512)`, `$QuestionDescription` `@length(1, 1024)`,
//! `$MinSelectedChoices`/`$MaxSelectedChoices` `@range(min: 0)`, and
//! `ProfileTemplateChoice$ChoiceId` `@length(1, 64)`, `$ChoiceTitle` `@length(1, 512)`,
//! `$ChoiceDescription` `@length(1, 1024)` (`smithy_query(query="shape",
//! shape="ProfileTemplate,ProfileTemplateQuestion,ProfileTemplateChoice")`) — and a test
//! pins that, pins that each question's selection bounds are a REACHABLE bound within the
//! choices it offers — at least one choice may be selected and FEWER than the question
//! offers, so a selection past the published maximum exists for every question and is
//! refused — and pins that a discovered id round-trips through a created profile.
//!
//! The table is extensible by construction: another question the template asks is another
//! row, and nothing below it is keyed to how many rows there are.

use std::time::SystemTime;

use crate::ops::types::{
    ProfileChoice, ProfileTemplate, ProfileTemplateChoice, ProfileTemplateQuestion,
};

use super::official_lenses::midnight_utc;

/// `ProfileTemplate$TemplateName`: the name the service publishes its one profile
/// template under, within the modelled `ProfileName` `@length(3, 100)`.
pub const PROFILE_TEMPLATE_NAME: &str = "Wellarchitected Profile Template";

/// The revision of the template content below, as a calendar day.
///
/// `ProfileTemplate$CreatedAt`/`$UpdatedAt` are when the template was created and last
/// updated, and for content the SERVICE publishes that is when the revision a caller reads
/// was published ([`profile_template_published_at`]) — the same reading as
/// [`super::official_lenses::AUTHORED_CONTENT_REVISION`] for a published lens. A change to
/// the questions below changes it. Read from here rather than from the clock: a template
/// nobody can revise must report the same instants to every caller.
pub const PROFILE_TEMPLATE_REVISION: &str = "2025-02-19";

/// One choice a template question offers: the shape of `ProfileTemplateChoice`, as the
/// table holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProfileTemplateChoiceEntry {
    /// `ProfileTemplateChoice$ChoiceId` — what a request's `SelectedChoiceIds` names the
    /// choice by, unique within the question that offers it.
    pub choice_id: &'static str,
    /// `$ChoiceTitle`: the choice, in one line.
    pub title: &'static str,
    /// `$ChoiceDescription`: what selecting it means. Optional on the shape, and every
    /// entry here carries one.
    pub description: &'static str,
}

/// One question the profile template asks: the shape of `ProfileTemplateQuestion`, as the
/// table holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProfileTemplateQuestionEntry {
    /// `ProfileTemplateQuestion$QuestionId` — the key of the table, and what a profile's
    /// answer is recorded under.
    pub question_id: &'static str,
    /// `$QuestionTitle`: the question, as it is asked.
    pub title: &'static str,
    /// `$QuestionDescription`: what the answer is used for.
    pub description: &'static str,
    /// `$QuestionChoices`: the choices this question offers, in the template's own order.
    pub choices: &'static [ProfileTemplateChoiceEntry],
    /// `$MinSelectedChoices`: the fewest choices an answer to this question selects — `0`
    /// for a question a profile may leave unanswered.
    pub min_selected_choices: i32,
    /// `$MaxSelectedChoices`: the most choices an answer to this question selects — `1`
    /// for a question that asks for exactly one of its choices.
    pub max_selected_choices: i32,
    /// Whether a created profile has to ANSWER this question
    /// ([`super::answerable_template_questions`]).
    ///
    /// A profile is built from this template and the service refuses a create that leaves
    /// one of the questions it has to answer unanswered, naming those questions
    /// ([`super::unanswered_questions_exception`]) — but not every published question is one
    /// of them: a question a profile may start out saying nothing about, and answer in a
    /// later revision, is left out of that set. So the requirement is this row's own datum
    /// rather than a reading of [`Self::min_selected_choices`], which bounds a selection of
    /// this question when one is made.
    pub answer_required: bool,
}

impl ProfileTemplateQuestionEntry {
    /// This row as the `ProfileTemplateQuestion` `GetProfileTemplate` reports.
    pub fn to_template_question(&self) -> ProfileTemplateQuestion {
        ProfileTemplateQuestion {
            question_id: Some(self.question_id.to_string()),
            question_title: Some(self.title.to_string()),
            question_description: Some(self.description.to_string()),
            question_choices: Some(
                self.choices
                    .iter()
                    .map(|choice| ProfileTemplateChoice {
                        choice_id: Some(choice.choice_id.to_string()),
                        choice_title: Some(choice.title.to_string()),
                        choice_description: Some(choice.description.to_string()),
                    })
                    .collect(),
            ),
            min_selected_choices: Some(self.min_selected_choices),
            max_selected_choices: Some(self.max_selected_choices),
        }
    }

    /// This question's choices as a PROFILE reports them (`ProfileQuestion$QuestionChoices`
    /// is a `ProfileChoice` list, carrying the same three members
    /// `ProfileTemplateChoice` does), so the catalog a profile reports and the one the
    /// template publishes are the same rows.
    pub fn choice_catalog(&self) -> Vec<ProfileChoice> {
        self.choices
            .iter()
            .map(|choice| ProfileChoice {
                choice_id: Some(choice.choice_id.to_string()),
                choice_title: Some(choice.title.to_string()),
                choice_description: Some(choice.description.to_string()),
            })
            .collect()
    }

    /// Whether `choice_id` names one of this question's choices — a choice belongs to the
    /// question that offers it, so this is what a selection is judged against.
    pub fn offers_choice(&self, choice_id: &str) -> bool {
        self.choices
            .iter()
            .any(|choice| choice.choice_id == choice_id)
    }
}

/// The questions the published profile template asks, in the template's own order: the
/// phase of cloud adoption the organization is in first, then the business value its
/// workloads represent, then the lifecycle phase those workloads are at, then the industries
/// they serve, and last the type of organization around them — which is the one question a
/// profile may be created without answering.
///
/// A profile is the published questionnaire answered, and a read of one reports the
/// questions it answers in this order ([`super::profile_questions_of`]), so a client that
/// walks a profile beside the template it fetched meets those questions in the order the
/// template asks them. The
/// questions a create has to answer are published in this order too, which is the order the
/// service's own refusal of an incomplete create names them in
/// ([`super::answerable_template_questions`]).
///
/// The ids, the order and the published wording this emulator carries are the service's own
/// (see this module's docs); every value sits
/// inside the bounds the modelled shapes publish, which a test pins.
pub const PROFILE_TEMPLATE_QUESTIONS: &[ProfileTemplateQuestionEntry] = &[
    ProfileTemplateQuestionEntry {
        // The published question the template opens with: the phase of cloud adoption the
        // ORGANIZATION around the workloads is in, which is why its id is not in the
        // `profile-` family the questions about the workloads themselves carry.
        question_id: "org-cloud-adoption-phase",
        title: "What is the current cloud adoption phase for the organization architecting \
                or operating the workloads in this profile?",
        description: "Consider your organization's experience and education about cloud best \
                      practices. The AWS Cloud Adoption Framework (AWS CAF) provides \
                      additional details to help you better determine your current phase of \
                      adoption. (Select the best option.)",
        // The phases the AWS Cloud Adoption Framework publishes, in the order it presents
        // them, each under the `ChoiceId` the template publishes it as.
        choices: &[
            ProfileTemplateChoiceEntry {
                choice_id: "adoption-envision",
                title: "Envision Adoption Phase",
                description: "The Envision phase focuses on demonstrating how the cloud will \
                              help accelerate your business outcomes. It does so by \
                              identifying and prioritizing transformation opportunities \
                              across each of the four transformation domains, in line with \
                              your strategic business objectives. Associating your \
                              transformation initiatives with key stakeholders (senior \
                              individuals capable of influencing and driving change) and \
                              measurable business outcomes will help you demonstrate value as \
                              you progress through your transformation journey.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "adoption-align",
                title: "Align Adoption Phase",
                description: "The Align phase focuses on identifying capability gaps across \
                              the six AWS CAF perspectives, identifying cross-organizational \
                              dependencies, and surfacing stakeholder concerns and \
                              challenges. Doing so helps you create action plans for \
                              improving your cloud readiness, ensure stakeholder alignment, \
                              and facilitate relevant organizational change management \
                              activities.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "adoption-launch",
                title: "Launch Adoption Phase",
                description: "The Launch phase focuses on delivering pilot initiatives in \
                              production and on demonstrating incremental business value. \
                              Pilots should have a meaningful impact on your business and \
                              their learnings should help influence future direction.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "adoption-scale",
                title: "Scale Adoption Phase",
                description: "The Scale phase focuses on expanding production pilots and \
                              business value to the desired scale and ensuring that the \
                              business benefits associated with your cloud investments are \
                              realized and sustained.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "adoption-optimize",
                title: "Post-Adoption Optimization Phase",
                description: "The organization already operates in the cloud and is \
                              optimizing the workloads it has migrated or built there.",
            },
        ],
        // The question asks for the phase the organization is in, so exactly one of the
        // phases answers it.
        min_selected_choices: 1,
        max_selected_choices: 1,
        // One of the questions the service names when it refuses a create that leaves a
        // question of the template unanswered.
        answer_required: true,
    },
    ProfileTemplateQuestionEntry {
        question_id: "profile-business-priorities",
        title: "What is the business value that workloads in this profile represent for your \
                team, organization, or company?",
        description: "The business value selected here is what a review weighs most heavily, \
                      so answer it for the business rather than for one workload.",
        // The published kinds of business value, in the order the template offers them, each
        // under the `ChoiceId` the template publishes it as: how much of the business rests
        // on the workloads, from the ones it cannot operate without down to the ones that
        // exist to try something out.
        choices: &[
            ProfileTemplateChoiceEntry {
                choice_id: "value-business-critical",
                title: "Business-Critical Workloads",
                description: "The business cannot operate while these workloads are down, so a \
                              review of them weighs staying available and protected above \
                              everything else.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "value-external-strategic",
                title: "Strategic External-facing Workloads",
                description: "These workloads carry a strategic initiative to the people \
                              outside the organization it is aimed at.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "value-internal-strategic",
                title: "Strategic Internal-facing Workloads",
                description: "These workloads carry a strategic initiative for the \
                              organization's own teams.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "value-internal-business",
                title: "Internal Business Workloads",
                description: "These workloads run the business day to day for the \
                              organization's own teams.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "value-general-use",
                title: "General Use Workloads",
                description: "These workloads serve general purposes, and the business \
                              tolerates an interruption of them.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "value-experiment-test",
                title: "Experiment and Test Workloads",
                description: "These workloads exist to try something out, and nothing the \
                              business depends on runs on them.",
            },
        ],
        // The question asks what the workloads are worth to the business, so exactly one of
        // the kinds of value it offers answers it.
        min_selected_choices: 1,
        max_selected_choices: 1,
        answer_required: true,
    },
    ProfileTemplateQuestionEntry {
        // The published question about the WORKLOADS a profile covers rather than about the
        // organization around them: where they sit in their architectural and operational
        // lifecycle.
        question_id: "profile-workload-lifecycle",
        title: "What is the current architectural and operational lifecycle phase of the \
                workloads in this profile?",
        description: "A profile covers a set of workloads, and the phase they are at decides \
                      which best practices a review of them raises first, so select the phase \
                      that describes them.",
        choices: &[
            ProfileTemplateChoiceEntry {
                choice_id: "planning",
                title: "Being planned",
                description: "The workload is being designed and nothing is running yet.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "in-development",
                title: "In development",
                description: "The workload is being built and is not serving traffic yet.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "pre-production",
                title: "In pre-production",
                description: "The workload is running and being validated before it serves \
                              customers.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "production",
                title: "In production",
                description: "The workload is serving customers.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "sunsetting",
                title: "Being retired",
                description: "The workload is being wound down and its traffic moved elsewhere.",
            },
        ],
        // The question asks for the phase those workloads are AT, so exactly one of the
        // phases answers it.
        min_selected_choices: 1,
        max_selected_choices: 1,
        answer_required: true,
    },
    ProfileTemplateQuestionEntry {
        question_id: "profile-industry",
        title: "Which industries best describe the workloads this profile is used to review?",
        description: "The industry a workload serves decides which best practices a review \
                      raises first, and a profile covers a set of workloads that may serve \
                      more than one, so select the industries that describe them.",
        choices: &[
            ProfileTemplateChoiceEntry {
                choice_id: "financial-services",
                title: "Financial services",
                description: "Banking, payments, capital markets or insurance workloads.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "healthcare-and-life-sciences",
                title: "Healthcare and life sciences",
                description: "Care delivery, medical devices, pharmaceutical or research \
                              workloads.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "retail-and-consumer-goods",
                title: "Retail and consumer goods",
                description: "Storefront, fulfilment, supply-chain or consumer-brand workloads.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "manufacturing",
                title: "Manufacturing",
                description: "Industrial, automotive or process-manufacturing workloads.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "media-and-entertainment",
                title: "Media and entertainment",
                description: "Publishing, broadcast, streaming or gaming workloads.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "education",
                title: "Education",
                description: "Teaching, research or student-administration workloads.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "government",
                title: "Government",
                description: "Citizen-service, defence or public-administration workloads.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "telecommunications",
                title: "Telecommunications",
                description: "Network, subscriber or connectivity-service workloads.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "other",
                title: "Another industry",
                description: "An industry none of the choices above describes.",
            },
        ],
        // A profile covers a SET of workloads, and that set serves as many industries as the
        // organization has lines of business — a payments platform beside the retail
        // storefront it settles for is the ordinary case — so an answer selects every industry
        // that describes them. Bounded BELOW the industries the question offers, for the
        // reason the question before it is: a profile records the few industries a review is
        // weighed for, and a selection covering the whole catalog would prioritize nothing, so
        // the published maximum stays a bound a caller can reach and exceed.
        min_selected_choices: 1,
        max_selected_choices: 3,
        answer_required: true,
    },
    ProfileTemplateQuestionEntry {
        // The question the template publishes LAST: what the organization around those
        // workloads is.
        question_id: "profile-industry-type",
        title: "Which industry type best describes your organization?",
        description: "An organization's industry type is what its review is compared against, \
                      so exactly one of these describes it.",
        choices: &[
            ProfileTemplateChoiceEntry {
                choice_id: "enterprise",
                title: "Enterprise",
                description: "A large organization running many workloads across several \
                              business units.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "public-sector",
                title: "Public sector",
                description: "A government, education or non-profit organization.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "small-or-medium-business",
                title: "Small or medium business",
                description: "An organization running a small number of workloads with a small \
                              operations team.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "startup",
                title: "Startup",
                description: "An organization whose workloads are still finding their market.",
            },
            ProfileTemplateChoiceEntry {
                choice_id: "independent-software-vendor",
                title: "Independent software vendor",
                description: "An organization whose workloads are the software it sells to \
                              others.",
            },
        ],
        min_selected_choices: 1,
        max_selected_choices: 1,
        // NOT one of the questions a create has to answer: a profile may be created saying
        // nothing about the organization it is built for, and answer this question in a later
        // revision (see [`ProfileTemplateQuestionEntry::answer_required`]).
        answer_required: false,
    },
];

/// The ONE question the published template asks under `question_id`, when it asks it.
///
/// `QuestionId` is how a profile's answers are keyed, so this is the lookup every reading
/// of "what does this question say?" goes through — `None` for a question the template
/// does not publish, which has no published text to report.
pub fn profile_template_question(
    question_id: &str,
) -> Option<&'static ProfileTemplateQuestionEntry> {
    PROFILE_TEMPLATE_QUESTIONS
        .iter()
        .find(|question| question.question_id == question_id)
}

/// When the revision of the template this emulator publishes was published — midnight UTC
/// of the day [`PROFILE_TEMPLATE_REVISION`] names.
pub fn profile_template_published_at() -> SystemTime {
    midnight_utc(PROFILE_TEMPLATE_REVISION)
}

/// The `ProfileTemplate` `GetProfileTemplate` reports: the published name, every question
/// of [`PROFILE_TEMPLATE_QUESTIONS`] in the template's own order, and the instants the
/// revision those questions belong to was published.
///
/// The only place the response is built, so two readings of the template cannot differ,
/// and `CreatedAt` equals `UpdatedAt` because nothing has revised what the service
/// published.
pub fn profile_template() -> ProfileTemplate {
    let published_at = super::whole_second_timestamp(profile_template_published_at());
    ProfileTemplate {
        template_name: Some(PROFILE_TEMPLATE_NAME.to_string()),
        template_questions: Some(
            PROFILE_TEMPLATE_QUESTIONS
                .iter()
                .map(ProfileTemplateQuestionEntry::to_template_question)
                .collect(),
        ),
        created_at: Some(published_at),
        updated_at: Some(published_at),
    }
}
