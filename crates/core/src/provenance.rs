//! Where a claim came from, and how much that is worth.
//!
//! # The invariant
//!
//! [`Provenance::Inferred`] has **no transition** into any other variant.
//! There is no `promote`, no `From<Inferred>`, no `with_source`. If you find
//! yourself wanting one, the claim needs to be re-derived from a real source,
//! not relabelled.
//!
//! This is the structural form of the rule that an inferred claim can never be
//! silently promoted to a stated fact.

use crate::ids::{EvidenceId, Pmid};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// How much weight a claim carries, ordered worst to best.
///
/// Derived from provenance; never set by hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceTier {
    /// A model or a human reasoned to it. Lowest tier by construction.
    Inferred = 0,
    /// A tool computed it from inputs we can name.
    Computed = 1,
    /// A curated database asserts it.
    Database = 2,
    /// A primary source reports it, with a citation.
    Primary = 3,
}

/// Which database a claim was read out of.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DbSource {
    Ensembl,
    Hgnc,
    UniProt,
    Gtex,
    HumanProteinAtlas,
    DepMap,
    OpenTargets,
    ChEmbl,
    DrugCentral,
    OnSides,
    OpenFda,
    PubTator,
    SigComLincs,
    Lincs,
    Tahoe,
    MatrixEveryCure,
    /// Anything not yet promoted to a variant. Name it exactly.
    Other(String),
}

/// The origin of a claim.
///
/// Variants are ordered from strongest to weakest in [`EvidenceTier`], not here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Provenance {
    /// A paper says so. Requires a real PMID.
    Primary {
        pmid: Pmid,
        /// Where in the paper, when known: "Fig 3B", "Methods 2.10".
        locus: Option<String>,
    },
    /// A database says so, as of a date. The date is not optional: these
    /// sources change under us, and a case must be auditable months later.
    Database {
        source: DbSource,
        accession: String,
        queried: DateTime<Utc>,
    },
    /// A tool computed it. Pinning tool and version is what makes it repeatable.
    Computed {
        tool: String,
        version: String,
        params_hash: u64,
    },
    /// Reasoned from other evidence. Terminal: this never becomes anything else.
    Inferred {
        from: Vec<EvidenceId>,
        reasoning: String,
    },
}

impl Provenance {
    pub fn primary(pmid: Pmid, locus: Option<String>) -> Self {
        Self::Primary { pmid, locus }
    }

    pub fn database(
        source: DbSource,
        accession: impl Into<String>,
        queried: DateTime<Utc>,
    ) -> Self {
        Self::Database {
            source,
            accession: accession.into(),
            queried,
        }
    }

    pub fn computed(tool: impl Into<String>, version: impl Into<String>, params_hash: u64) -> Self {
        Self::Computed {
            tool: tool.into(),
            version: version.into(),
            params_hash,
        }
    }

    pub fn inferred(from: Vec<EvidenceId>, reasoning: impl Into<String>) -> Self {
        Self::Inferred {
            from,
            reasoning: reasoning.into(),
        }
    }

    pub fn tier(&self) -> EvidenceTier {
        match self {
            Self::Primary { .. } => EvidenceTier::Primary,
            Self::Database { .. } => EvidenceTier::Database,
            Self::Computed { .. } => EvidenceTier::Computed,
            Self::Inferred { .. } => EvidenceTier::Inferred,
        }
    }

    /// True when a human or model reasoned to this rather than reading it.
    ///
    /// Reports must distinguish stated from inferred; this is that flag.
    pub fn is_inferred(&self) -> bool {
        matches!(self, Self::Inferred { .. })
    }

    /// A short, human-readable citation for the report's evidence trace.
    pub fn citation(&self) -> String {
        match self {
            Self::Primary { pmid, locus } => match locus {
                Some(l) => format!("{pmid} ({l})"),
                None => pmid.to_string(),
            },
            Self::Database {
                source,
                accession,
                queried,
            } => format!(
                "{source:?}:{accession} (retrieved {})",
                queried.format("%Y-%m-%d")
            ),
            Self::Computed {
                tool,
                version,
                params_hash,
            } => format!("{tool} v{version} (params {params_hash:#x})"),
            Self::Inferred { from, .. } => {
                format!("inferred from {} record(s)", from.len())
            }
        }
    }
}

/// Which L1000 measurement tier a gene falls into.
///
/// Three, not two. `lm` is the 978 directly measured landmarks; `bing` is the
/// wider well-supported inferred set; neither is weakly imputed and should not
/// be trusted. Measured for our targets on 2026-10-17: CDKL2 and ADSS2 are both
/// `bing`, CDKL5 is neither. See decision D-009.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum L1000Tier {
    /// Not in the well-supported set. Treat values as noise.
    WeaklyImputed = 0,
    /// "Best inferred" — usable, but flagged as inference.
    Bing = 1,
    /// One of the 978 directly measured landmark genes.
    Landmark = 2,
}

impl L1000Tier {
    pub fn from_flags(is_lm: bool, is_bing: bool) -> Self {
        match (is_lm, is_bing) {
            (true, _) => Self::Landmark,
            (false, true) => Self::Bing,
            (false, false) => Self::WeaklyImputed,
        }
    }

    /// Whether a z-score for this gene may be used at all.
    pub fn is_usable(self) -> bool {
        self != Self::WeaklyImputed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn when() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 10, 17, 12, 0, 0).unwrap()
    }

    #[test]
    fn tiers_are_ordered_inferred_lowest() {
        assert!(EvidenceTier::Primary > EvidenceTier::Database);
        assert!(EvidenceTier::Database > EvidenceTier::Computed);
        assert!(EvidenceTier::Computed > EvidenceTier::Inferred);
    }

    #[test]
    fn provenance_maps_to_its_tier() {
        let p = Provenance::primary(Pmid::new(38326557).unwrap(), Some("Fig 3B".into()));
        assert_eq!(p.tier(), EvidenceTier::Primary);
        assert!(!p.is_inferred());

        let i = Provenance::inferred(vec![], "AMPK activation plausibly regulates the PNC");
        assert_eq!(i.tier(), EvidenceTier::Inferred);
        assert!(i.is_inferred());
    }

    #[test]
    fn database_claims_carry_their_query_date() {
        let p = Provenance::database(DbSource::UniProt, "P30520", when());
        assert!(p.citation().contains("2026-10-17"));
    }

    #[test]
    fn l1000_tiers_match_the_measured_flags() {
        // Values measured from GSE92742_Broad_LINCS_gene_info.txt.gz, 2026-10-17.
        assert_eq!(L1000Tier::from_flags(false, true), L1000Tier::Bing); // CDKL2
        assert_eq!(L1000Tier::from_flags(false, true), L1000Tier::Bing); // ADSS2
        assert_eq!(
            L1000Tier::from_flags(false, false),
            L1000Tier::WeaklyImputed // CDKL5 -- not screenable via L1000
        );
        assert!(L1000Tier::Bing.is_usable());
        assert!(!L1000Tier::WeaklyImputed.is_usable());
    }

    #[test]
    fn inferred_provenance_round_trips_without_gaining_a_source() {
        let i = Provenance::inferred(vec![EvidenceId::new("ev-1").unwrap()], "pathway logic only");
        let json = serde_json::to_string(&i).unwrap();
        let back: Provenance = serde_json::from_str(&json).unwrap();
        assert_eq!(back.tier(), EvidenceTier::Inferred);
        assert!(back.is_inferred());
    }

    #[test]
    fn a_citation_names_its_source_at_every_tier() {
        let primary = Provenance::primary(Pmid::new(22028826).unwrap(), Some("Fig 2A".into()));
        assert_eq!(primary.citation(), "PMID:22028826 (Fig 2A)");
        let bare = Provenance::primary(Pmid::new(22028826).unwrap(), None);
        assert_eq!(bare.citation(), "PMID:22028826");

        // A database claim carries the date it was queried, because a live
        // source can move between runs (invariant 4).
        let db = Provenance::database(DbSource::Gtex, "ENSG00000138769", when());
        assert_eq!(db.tier(), EvidenceTier::Database);
        assert_eq!(db.citation(), "Gtex:ENSG00000138769 (retrieved 2026-10-17)");

        let computed = Provenance::computed("foldseek", "9.427", 0xbeef);
        assert_eq!(computed.citation(), "foldseek v9.427 (params 0xbeef)");

        let inferred = Provenance::inferred(
            vec![EvidenceId::new("a").unwrap(), EvidenceId::new("b").unwrap()],
            "paralog of a measured gene",
        );
        assert_eq!(inferred.citation(), "inferred from 2 record(s)");
        assert!(inferred.is_inferred());
        assert!(!computed.is_inferred());
    }

    #[test]
    fn a_landmark_flag_wins_over_bing() {
        // A landmark gene is also in the bing set; the direct measurement is
        // the tier that describes it.
        assert_eq!(L1000Tier::from_flags(true, true), L1000Tier::Landmark);
        assert_eq!(L1000Tier::from_flags(true, false), L1000Tier::Landmark);
        assert!(L1000Tier::Landmark.is_usable());
    }
}
