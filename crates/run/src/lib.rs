//! One wiring for running a case, shared by the `dr` command line and the
//! `dr-console` desktop app (`D-080`).
//!
//! `D-028` is why this exists. A second entry point that resolved its own
//! inputs, with its own defaults, is how `--structures` and `--redundancy`
//! were parsed and then silently dropped by three commands. A desktop app is a
//! second entry point. So both binaries describe a run as an [`InputSpec`],
//! resolve it through [`Resolved::load`], run it through [`run_case`] and
//! record it through [`Recording`], and neither has a default the other lacks.

/// The version this build reports: the release it was built as, or the
/// workspace version in a build that is no release.
///
/// The release workflow sets `DR_RELEASE_VERSION` to the tag's version, so a
/// release candidate says `0.2.0-rc.1` here and in every run it records,
/// and is told apart from the release it is a candidate for.
pub const VERSION: &str = match option_env!("DR_RELEASE_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

pub mod gene;
pub mod inputs;
pub mod library;
pub mod record;
pub mod registry;
pub mod review;
pub mod survey;
pub mod table;

pub use gene::{ResolvedGene, resolve_gene};
pub use inputs::{
    DEFAULT_EXTRACT_MAX_STATEMENTS, DEFAULT_MAX_TARGETS, DEFAULT_SIGCOM_LIMIT, EvidenceArm,
    InputSpec, Resolved, SurveySpec,
};
pub use record::Recording;
pub use survey::SurveyReader;

use dr_layer1::{CaseInput, Layer1Report};
use dr_layer2::extract::ExtractionRoute;
use dr_layer2::{Layer2Config, Layer2Report};
use dr_layer3::{Layer3Error, Layer3Report, RunStage};
use dr_sources::Fetcher;

/// The three reports one case run produces.
#[derive(Debug, Clone)]
pub struct CaseRun {
    pub layer1: Layer1Report,
    pub layer2: Layer2Report,
    pub layer3: Layer3Report,
}

/// The Layer 2 configuration a spec describes.
pub fn layer2_config(spec: &InputSpec) -> Layer2Config {
    Layer2Config {
        max_targets: spec.max_targets,
        sigcom_limit: spec.sigcom_limit,
        curated: spec.evidence.curated(),
        ..Layer2Config::default()
    }
}

/// Run one case through all three layers, announcing each stage.
///
/// `route` is the caller's because the paid extraction route needs a model
/// client and a credential that only the command line builds; the console
/// always passes [`ExtractionRoute::Off`].
pub async fn run_case(
    fetcher: &Fetcher,
    spec: &InputSpec,
    resolved: &Resolved,
    case: &CaseInput,
    route: &ExtractionRoute<'_>,
    // The caller's, like `route`: reading a label's peak blood level asks a
    // signed-in model (`D-087`).
    exposure: &dr_layer3::exposure::ExposureRoute<'_>,
    on_stage: &mut (dyn FnMut(RunStage) + Send),
) -> Result<CaseRun, Layer3Error> {
    let config = layer2_config(spec);
    let (layer1, layer2, mut layer3) = dr_layer3::run_live_case_reporting(
        fetcher,
        resolved.layer2_inputs(),
        case,
        &config,
        resolved.layer1_inputs(),
        route,
        &resolved.ema_lookup(),
        resolved.cell_lines(),
        &resolved.transfer,
        exposure,
        on_stage,
    )
    .await?;
    if let (Some(survey), Some(replication)) = (&spec.survey, resolved.survey_policy) {
        on_stage(RunStage::SurveyingLiterature);
        layer3.literature = match &survey.reader {
            Some(model) => {
                survey::survey_case(
                    fetcher,
                    survey,
                    &spec.workspace,
                    replication,
                    case,
                    &layer2,
                    &layer3,
                    &SurveyReader {
                        model,
                        tool: survey.reader_tool.clone(),
                    },
                    &resolved.ema_lookup(),
                    match route {
                        ExtractionRoute::On { free_copies, .. } => free_copies,
                        ExtractionRoute::Off => &dr_sources::free_copy::FreeCopyRoute::Off,
                    },
                )
                .await
            }
            // Every fetched paper is read, so a survey with no reader
            // fetches nothing.
            None => dr_core::disease_model::LiteratureEvidence::Failed {
                why: "no model was named to read the papers, and every fetched paper is read"
                    .into(),
            },
        };
    }
    Ok(CaseRun {
        layer1,
        layer2,
        layer3,
    })
}
