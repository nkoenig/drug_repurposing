//! Whether a dose on a drug's label reaches the concentration an experiment tested
//! (`D-087`, closing `OQ-43`).
//!
//! The human's ruling, 2026-12-12: a peak **blood** level at a label's
//! dose, at or above the tested concentration, is enough for a record to be
//! reachable, and the record says the level is blood and not tissue. So the
//! comparison is between two concentrations, each with the words it was read
//! from, and the result is a state and never a bare `bool`: "the label states
//! no peak" and "the peak is below the tested concentration" are different
//! claims, and only the second is about the drug.

use serde::{Deserialize, Serialize};

/// A concentration's unit. Closed, so an unrecognised unit is a parse
/// failure and never a guess.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConcentrationUnit {
    Nanomolar,
    Micromolar,
    Millimolar,
    NanogramPerMl,
    MicrogramPerMl,
    MilligramPerMl,
}

impl ConcentrationUnit {
    pub const ALL: [Self; 6] = [
        Self::Nanomolar,
        Self::Micromolar,
        Self::Millimolar,
        Self::NanogramPerMl,
        Self::MicrogramPerMl,
        Self::MilligramPerMl,
    ];

    pub const fn label(&self) -> &'static str {
        match self {
            Self::Nanomolar => "nM",
            Self::Micromolar => "uM",
            Self::Millimolar => "mM",
            Self::NanogramPerMl => "ng/mL",
            Self::MicrogramPerMl => "mcg/mL",
            Self::MilligramPerMl => "mg/mL",
        }
    }

    /// The spellings read as this unit, compared whole and without regard to
    /// case. `μ` (Greek mu) and `µ` (micro sign) are different characters and
    /// labels use both.
    fn spellings(&self) -> &'static [&'static str] {
        match self {
            Self::Nanomolar => &["nm", "nmol/l"],
            Self::Micromolar => &["um", "µm", "μm", "umol/l", "µmol/l", "μmol/l", "mcmol/l"],
            Self::Millimolar => &["mm", "mmol/l"],
            Self::NanogramPerMl => &["ng/ml", "mcg/l", "ug/l", "µg/l", "μg/l"],
            Self::MicrogramPerMl => &["mcg/ml", "ug/ml", "µg/ml", "μg/ml", "mg/l"],
            Self::MilligramPerMl => &["mg/ml", "g/l"],
        }
    }

    /// Read a unit as written. `mg/L` reads as [`Self::MicrogramPerMl`],
    /// which is the same amount.
    pub fn parse(written: &str) -> Option<Self> {
        let w: String = written
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .to_lowercase();
        Self::ALL
            .into_iter()
            .find(|u| u.spellings().contains(&w.as_str()))
    }

    /// Moles per litre in one of this unit, for a molar unit.
    const fn molar_scale(&self) -> Option<f64> {
        match self {
            Self::Nanomolar => Some(1e-9),
            Self::Micromolar => Some(1e-6),
            Self::Millimolar => Some(1e-3),
            _ => None,
        }
    }

    /// Grams per litre in one of this unit, for a mass unit.
    const fn mass_scale(&self) -> Option<f64> {
        match self {
            Self::NanogramPerMl => Some(1e-6),
            Self::MicrogramPerMl => Some(1e-3),
            Self::MilligramPerMl => Some(1.0),
            _ => None,
        }
    }
}

/// A concentration as stated: a positive number and a unit.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Concentration {
    pub value: f64,
    pub unit: ConcentrationUnit,
}

impl Concentration {
    /// `None` unless `value` is finite and above zero.
    pub fn new(value: f64, unit: ConcentrationUnit) -> Option<Self> {
        (value.is_finite() && value > 0.0).then_some(Self { value, unit })
    }

    /// Read a dose written as one number and one unit, such as `10 uM`.
    /// Anything else, a range or two doses included, is `None`: the
    /// comparison needs one concentration and will not pick.
    pub fn parse(written: &str) -> Option<Self> {
        let w = written.trim();
        let split = w.find(|c: char| !(c.is_ascii_digit() || c == '.'))?;
        let (number, unit) = w.split_at(split);
        Self::new(number.parse().ok()?, ConcentrationUnit::parse(unit)?)
    }

    /// Micromoles per litre. A mass unit needs the molecular weight in
    /// g/mol; `None` when it is needed and not given.
    pub fn micromolar(&self, molecular_weight: Option<f64>) -> Option<f64> {
        if let Some(scale) = self.unit.molar_scale() {
            return Some(self.value * scale * 1e6);
        }
        let grams_per_litre = self.value * self.unit.mass_scale()?;
        let mw = molecular_weight.filter(|m| m.is_finite() && *m > 0.0)?;
        Some(grams_per_litre / mw * 1e6)
    }
}

impl std::fmt::Display for Concentration {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {}", self.value, self.unit.label())
    }
}

/// A peak blood level read from a drug label, with the words it rests on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlasmaPeak {
    pub level: Concentration,
    /// The dose the label gives the level for, as the label writes it.
    pub dose: String,
    /// The label's sentence, verbatim.
    pub quote: String,
    /// The label read: its product name and SPL set id.
    pub label: String,
    /// Who read it. A model's reading is not scored against anything.
    pub read_by: String,
}

/// What is known about whether a dose on the label reaches the tested
/// concentration.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "exposure", rename_all = "snake_case")]
pub enum Exposure {
    /// The run did not ask. The serde default, so a report written before
    /// this field loads as not asked.
    #[default]
    NotAssessed,
    /// The experiment states no single concentration to compare against.
    NoTestedConcentration,
    /// No peak level could be read from a label, and why. A claim about the
    /// label or the reading, not about the drug.
    NoPeakRead { reason: String },
    /// The two concentrations are in mass and molar units and no molecular
    /// weight was found to convert between them.
    NoMolecularWeight {
        tested: Concentration,
        peak: PlasmaPeak,
    },
    /// Both are in hand and comparable.
    Compared {
        tested: Concentration,
        peak: PlasmaPeak,
        /// The two figures in one unit: micromolar, or mcg/mL when both
        /// were stated by mass and no conversion was needed.
        tested_in_common: f64,
        peak_in_common: f64,
        common_unit: ConcentrationUnit,
        /// g/mol and where it came from, when a conversion needed it.
        molecular_weight: Option<(f64, String)>,
    },
}

impl Exposure {
    /// Compare a tested concentration with a label's peak.
    ///
    /// Two molar figures, or two mass figures, compare directly. One of each
    /// needs the molecular weight, and without it the state says so.
    pub fn compare(
        tested: Concentration,
        peak: PlasmaPeak,
        molecular_weight: Option<(f64, String)>,
    ) -> Self {
        let both_molar =
            tested.unit.molar_scale().is_some() && peak.level.unit.molar_scale().is_some();
        if let (Some(t), Some(p)) = (tested.unit.mass_scale(), peak.level.unit.mass_scale()) {
            return Self::Compared {
                tested_in_common: tested.value * t * 1e3,
                peak_in_common: peak.level.value * p * 1e3,
                common_unit: ConcentrationUnit::MicrogramPerMl,
                tested,
                peak,
                molecular_weight: None,
            };
        }
        let mw = molecular_weight.as_ref().map(|(m, _)| *m);
        match (tested.micromolar(mw), peak.level.micromolar(mw)) {
            (Some(tested_in_common), Some(peak_in_common)) => Self::Compared {
                tested,
                peak,
                tested_in_common,
                peak_in_common,
                common_unit: ConcentrationUnit::Micromolar,
                molecular_weight: molecular_weight.filter(|_| !both_molar),
            },
            _ => Self::NoMolecularWeight { tested, peak },
        }
    }

    /// Whether the label's peak blood level is at or above the tested
    /// concentration. `false` for every state that did not compare.
    pub fn reaches(&self) -> bool {
        matches!(
            self,
            Self::Compared { tested_in_common, peak_in_common, .. }
                // Two spellings of one level (1.1 mcg/mL, 1100 ng/mL) differ in
                // the last binary digit; equal counts as reaching.
                if *peak_in_common >= *tested_in_common * (1.0 - 1e-9)
        )
    }

    /// One line for a report.
    pub fn describe(&self) -> String {
        match self {
            Self::NotAssessed => "label blood level not looked up in this run".into(),
            Self::NoTestedConcentration => {
                "the experiment states no single concentration to compare a blood level with".into()
            }
            Self::NoPeakRead { reason } => {
                format!("no peak blood level read from a label: {reason}")
            }
            Self::NoMolecularWeight { tested, peak } => format!(
                "tested at {tested}, label peak {} after {}; no molecular weight found to compare them",
                peak.level, peak.dose
            ),
            Self::Compared {
                tested,
                peak,
                tested_in_common,
                peak_in_common,
                common_unit,
                molecular_weight,
            } => {
                let verdict = if self.reaches() {
                    "at or above"
                } else {
                    "below"
                };
                let unit = common_unit.label();
                let mw = molecular_weight
                    .as_ref()
                    .map(|(m, src)| format!(", converted at {m} g/mol ({src})"))
                    .unwrap_or_default();
                format!(
                    "label peak blood level {} after {} = {peak_in_common:.3} {unit}, {verdict} the {tested} tested = {tested_in_common:.3} {unit}{mw}; label: {}; read by {}; \"{}\"",
                    peak.level, peak.dose, peak.label, peak.read_by, peak.quote
                )
            }
        }
    }
}

/// Printed on every record whose dose basis rests on a blood level.
pub const BLOOD_LEVEL_ONLY: &str = "blood level only: nothing here shows the drug reaches this concentration in the tissue \
     the disease affects, the peak was read from the label by a model whose readings are \
     not scored, and nothing checks that the label's dose is an ordinary adult oral one";

#[cfg(test)]
mod tests {
    use super::*;

    fn peak(value: f64, unit: ConcentrationUnit) -> PlasmaPeak {
        PlasmaPeak {
            level: Concentration::new(value, unit).unwrap(),
            dose: "300 mg".into(),
            quote: "a sentence".into(),
            label: "TEST".into(),
            read_by: "test".into(),
        }
    }

    #[test]
    fn a_dose_is_read_only_as_one_number_and_one_known_unit() {
        let c = Concentration::parse("10 uM").unwrap();
        assert_eq!((c.value, c.unit), (10.0, ConcentrationUnit::Micromolar));
        assert_eq!(
            Concentration::parse("0.125 µM").unwrap().unit,
            ConcentrationUnit::Micromolar
        );
        assert_eq!(
            Concentration::parse("3 mcg/mL").unwrap().unit,
            ConcentrationUnit::MicrogramPerMl
        );
        for not_one in [
            "10",
            "uM",
            "10-20 uM",
            "10 uM, 24 h",
            "10 units",
            "0 uM",
            "",
        ] {
            assert!(Concentration::parse(not_one).is_none(), "{not_one}");
        }
    }

    #[test]
    fn mass_and_molar_compare_only_through_a_molecular_weight() {
        let tested = Concentration::parse("10 uM").unwrap();
        let e = Exposure::compare(
            tested,
            peak(3.0, ConcentrationUnit::MicrogramPerMl),
            Some((150.0, "test".into())),
        );
        // 3 mg/L over 150 g/mol is 20 uM.
        match &e {
            Exposure::Compared {
                peak_in_common,
                molecular_weight,
                ..
            } => {
                assert!((peak_in_common - 20.0).abs() < 1e-9);
                assert!(molecular_weight.is_some());
            }
            other => panic!("{other:?}"),
        }
        assert!(e.reaches());
        assert!(e.describe().contains("at or above"));

        let none = Exposure::compare(tested, peak(3.0, ConcentrationUnit::MicrogramPerMl), None);
        assert!(matches!(none, Exposure::NoMolecularWeight { .. }));
        assert!(!none.reaches());
    }

    #[test]
    fn a_peak_below_the_tested_concentration_does_not_reach_and_equal_does() {
        let tested = Concentration::parse("10 uM").unwrap();
        let below = Exposure::compare(tested, peak(2.0, ConcentrationUnit::Micromolar), None);
        assert!(!below.reaches());
        assert!(below.describe().contains("below"));
        let equal = Exposure::compare(tested, peak(10.0, ConcentrationUnit::Micromolar), None);
        assert!(equal.reaches());
        // Two molar figures need no weight, so none is recorded.
        assert!(matches!(
            equal,
            Exposure::Compared {
                molecular_weight: None,
                ..
            }
        ));
    }

    #[test]
    fn two_mass_figures_compare_without_a_molecular_weight() {
        let tested = Concentration::parse("10 mcg/mL").unwrap();
        let e = Exposure::compare(
            tested,
            peak(30_000.0, ConcentrationUnit::NanogramPerMl),
            None,
        );
        assert!(e.reaches());
        assert!(e.describe().contains("30.000 mcg/mL"));
        let below = Exposure::compare(tested, peak(900.0, ConcentrationUnit::NanogramPerMl), None);
        assert!(matches!(below, Exposure::Compared { .. }));
        assert!(!below.reaches());
    }

    #[test]
    fn one_level_written_in_two_units_reaches() {
        // At or above counts, so an equal level must not read as below for
        // a difference in the last binary digit.
        use ConcentrationUnit::*;
        let mass = [
            (NanogramPerMl, 1e6),
            (MicrogramPerMl, 1e3),
            (MilligramPerMl, 1.0),
        ];
        let molar = [(Nanomolar, 1e6), (Micromolar, 1e3), (Millimolar, 1.0)];
        for family in [mass, molar] {
            for k in 1..=2000 {
                let base = f64::from(k) / 1000.0;
                for (tested_unit, tested_scale) in family {
                    for (peak_unit, peak_scale) in family {
                        let tested = Concentration::new(base * tested_scale, tested_unit).unwrap();
                        let e = Exposure::compare(tested, peak(base * peak_scale, peak_unit), None);
                        assert!(e.reaches(), "{base} {tested_unit:?} vs {peak_unit:?}");
                    }
                }
            }
        }
        // A level that is really lower still does not reach.
        let tested = Concentration::parse("1.1 mcg/mL").unwrap();
        assert!(!Exposure::compare(tested, peak(1099.0, NanogramPerMl), None).reaches());
    }

    #[test]
    fn no_state_but_a_comparison_reaches() {
        for e in [
            Exposure::NotAssessed,
            Exposure::NoTestedConcentration,
            Exposure::NoPeakRead {
                reason: "no section".into(),
            },
        ] {
            assert!(!e.reaches());
        }
    }
}
