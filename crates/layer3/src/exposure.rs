//! Looking up, for a run, the peak blood level each tested drug's label
//! states (`D-087`), and turning it into the [`Exposure`] a record is sorted
//! on.

use std::collections::BTreeMap;

use dr_core::compound::CompoundRef;
use dr_core::exposure::{Concentration, Exposure, PlasmaPeak};
use dr_layer2::Layer2Report;
use dr_sources::http::Fetcher;
use dr_sources::reader::ReaderModel;
use dr_sources::{label_peak, openfda};

/// Whether a run reads label peaks. The caller chooses: `On` asks a signed-in
/// model once per drug that has a measured amount at a stated concentration.
#[derive(Debug, Clone, Copy)]
pub enum ExposureRoute<'a> {
    Off,
    On {
        reader: &'a ReaderModel,
        /// The reader's tool or local engine, or none on this machine.
        tool: Option<&'a std::path::Path>,
    },
}

/// What one drug's label gave.
#[derive(Debug, Clone, PartialEq)]
pub struct LabelPeak {
    /// The peak, or why none is in hand.
    pub peak: Result<PlasmaPeak, String>,
    /// g/mol and its source, when the label states exactly one.
    pub molecular_weight: Option<(f64, String)>,
}

/// The peaks a run looked up. Two states, because "the run did not ask" and
/// "the run asked and this drug has none" are different claims (`D-023`).
#[derive(Debug, Clone, PartialEq)]
pub enum LabelPeaks {
    NotAsked,
    /// Keyed by the compound's name in upper case, as the safety map is.
    Asked(BTreeMap<String, LabelPeak>),
}

impl LabelPeaks {
    /// The exposure of a record whose amount was measured at `dose`.
    pub fn exposure_for(&self, compound: &str, dose: Option<&str>) -> Exposure {
        let Self::Asked(peaks) = self else {
            return Exposure::NotAssessed;
        };
        let Some(tested) = dose.and_then(Concentration::parse) else {
            return Exposure::NoTestedConcentration;
        };
        match peaks.get(&compound.to_ascii_uppercase()) {
            None => Exposure::NoPeakRead {
                reason: "no label was looked up for this compound".into(),
            },
            Some(LabelPeak {
                peak: Err(reason), ..
            }) => Exposure::NoPeakRead {
                reason: reason.clone(),
            },
            Some(LabelPeak {
                peak: Ok(peak),
                molecular_weight,
            }) => Exposure::compare(tested, peak.clone(), molecular_weight.clone()),
        }
    }

    /// The exposure of a record whose amount states no concentration.
    pub fn exposure_without_a_dose(&self, has_amount: bool) -> Exposure {
        match self {
            Self::Asked(_) if has_amount => Exposure::NoTestedConcentration,
            _ => Exposure::NotAssessed,
        }
    }
}

/// Read a peak for every compound in `l2` with a measured amount at one
/// stated concentration. Nothing else could be compared, so nothing else is
/// asked.
pub async fn gather(
    fetcher: &Fetcher,
    route: &ExposureRoute<'_>,
    l2: &Layer2Report,
    // The identities the direction check resolved from the same labels,
    // keyed as here.
    compounds: &BTreeMap<String, CompoundRef>,
) -> Result<LabelPeaks, openfda::OpenFdaError> {
    let ExposureRoute::On { reader, tool } = route else {
        return Ok(LabelPeaks::NotAsked);
    };
    let mut peaks: BTreeMap<String, LabelPeak> = BTreeMap::new();
    for tr in &l2.target_reports {
        let report = &tr.signature_report;
        for hit in report.hits.iter().chain(&report.opposing_measurements) {
            let key = hit.compound.to_ascii_uppercase();
            let comparable = hit.effect.quantified().is_some()
                && hit.dose.as_deref().and_then(Concentration::parse).is_some();
            if !comparable || peaks.contains_key(&key) {
                continue;
            }
            // A peak is read only off the compound's own label: another
            // product's label says nothing of it (`D-078`). Approval is a
            // label on the row and is not asked here (`D-086`).
            let refusal = match compounds.get(&key) {
                None => Some("the compound's identity was not resolved in this run"),
                Some(c) if c.name_differs_from_label() => {
                    Some("openFDA returned another product's label for this name")
                }
                Some(_) => None,
            };
            if let Some(reason) = refusal {
                peaks.insert(
                    key,
                    LabelPeak {
                        peak: Err(reason.into()),
                        molecular_weight: None,
                    },
                );
                continue;
            }
            let entry = match openfda::fetch_drug_label(fetcher, &hit.compound).await? {
                None => LabelPeak {
                    peak: Err("openFDA returned no label for this compound".into()),
                    molecular_weight: None,
                },
                Some((label, _)) => LabelPeak {
                    peak: label_peak::read_peak_with(
                        fetcher,
                        reader,
                        &label,
                        tool.map(std::path::Path::to_path_buf),
                    )
                    .await,
                    molecular_weight: label_peak::stated_molecular_weight(&label)
                        .map(|mw| (mw, "the label's description section".to_string())),
                },
            };
            peaks.insert(key, entry);
        }
    }
    Ok(LabelPeaks::Asked(peaks))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dr_core::exposure::ConcentrationUnit;

    fn asked(peak: Result<PlasmaPeak, String>, mw: Option<f64>) -> LabelPeaks {
        LabelPeaks::Asked(BTreeMap::from([(
            "ALLOPURINOL".to_string(),
            LabelPeak {
                peak,
                molecular_weight: mw.map(|m| (m, "test".into())),
            },
        )]))
    }

    fn peak() -> PlasmaPeak {
        PlasmaPeak {
            level: Concentration::new(3.0, ConcentrationUnit::MicrogramPerMl).unwrap(),
            dose: "300 mg".into(),
            quote: "q".into(),
            label: "ALLOPURINOL".into(),
            read_by: "test".into(),
        }
    }

    #[test]
    fn each_way_of_having_no_comparison_is_its_own_state() {
        assert_eq!(
            LabelPeaks::NotAsked.exposure_for("Allopurinol", Some("10 uM")),
            Exposure::NotAssessed
        );
        let a = asked(Ok(peak()), Some(136.11));
        assert_eq!(
            a.exposure_for("Allopurinol", None),
            Exposure::NoTestedConcentration
        );
        assert_eq!(
            a.exposure_for("Allopurinol", Some("10 uM, 24 h")),
            Exposure::NoTestedConcentration
        );
        assert!(matches!(
            a.exposure_for("Other", Some("10 uM")),
            Exposure::NoPeakRead { .. }
        ));
        assert!(matches!(
            asked(Err("no section".into()), None).exposure_for("allopurinol", Some("10 uM")),
            Exposure::NoPeakRead { reason } if reason == "no section"
        ));
        assert!(matches!(
            asked(Ok(peak()), None).exposure_for("allopurinol", Some("10 uM")),
            Exposure::NoMolecularWeight { .. }
        ));
        // 3 mg/L over 136.11 g/mol is about 22 uM, above the 10 uM tested.
        assert!(a.exposure_for("allopurinol", Some("10 uM")).reaches());
        assert_eq!(
            a.exposure_without_a_dose(true),
            Exposure::NoTestedConcentration
        );
        assert_eq!(a.exposure_without_a_dose(false), Exposure::NotAssessed);
    }
}
