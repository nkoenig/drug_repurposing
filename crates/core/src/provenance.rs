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
    /// A model read a number off a figure in a primary source (`D-068`).
    ///
    /// Below every tier whose value can be checked: the paper is real and the
    /// image is identified by its hash, but no text states the number, so
    /// nothing but the model's reading supports it. Its trust is measured
    /// against a hand-read figure gold set, never assumed.
    FigureReading = 1,
    /// A tool computed it from inputs we can name.
    Computed = 2,
    /// A curated database asserts it.
    Database = 3,
    /// A primary source reports it, with a citation.
    Primary = 4,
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

/// Which document a figure was read from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FigureDocument {
    /// The PubMed Central article, as PubTator exports it.
    Pmc { pmid: Pmid, pmcid: String },
    /// A free copy outside PMC (`D-064`), named by the URL its bytes came
    /// from and its version, because a preprint is not the published paper.
    FreeCopy {
        pmid: Pmid,
        url: String,
        version: String,
    },
}

impl FigureDocument {
    pub fn pmid(&self) -> Pmid {
        match self {
            Self::Pmc { pmid, .. } | Self::FreeCopy { pmid, .. } => *pmid,
        }
    }
}

/// Where a figure reading came from: the paper, the figure and panel, and
/// the exact image the model was shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FigureLocus {
    pub document: FigureDocument,
    /// The figure as the article labels it: `Figure 3`, or BioC's `fig3`.
    pub figure: String,
    /// The panel the model read the number from, as the model named it and
    /// the legend confirmed: `B`.
    pub panel: String,
    /// Where the image was fetched from after redirects. For a PDF page, the
    /// PDF's URL with `#page=N`.
    pub image_url: String,
    /// SHA-256 of the image bytes, hex. Identifies what the model saw even if
    /// the URL later serves something else.
    pub image_sha256: String,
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
    /// A database or a document says so, as of a date. The date is not
    /// optional: these sources change under us, and a case must be auditable
    /// months later.
    Database {
        source: DbSource,
        accession: String,
        queried: DateTime<Utc>,
        /// Where inside the source, when the source is a document rather than
        /// a queryable record: "Figure 1 caption", "Table 2". `Primary` has
        /// carried this since it was written; `Database` could not, so a
        /// claim read out of a file in this repository printed the file's
        /// accession and never the page (`D-057`, `D-079`).
        #[serde(default)]
        locus: Option<String>,
    },
    /// A tool computed it. Pinning tool and version is what makes it repeatable.
    Computed {
        tool: String,
        version: String,
        params_hash: u64,
    },
    /// A model read the number off a figure (`D-068`). Terminal like
    /// `Inferred`: there is no conversion to `Primary`, because the paper's
    /// text never states the number and reading a chart is not quoting it.
    FigureReading { locus: Box<FigureLocus> },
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
            locus: None,
        }
    }

    /// A database or document claim that also names where inside the source
    /// it is (`D-079`).
    ///
    /// Separate from [`Provenance::database`] rather than a fourth argument on
    /// it, because every existing caller reads a queryable record whose
    /// accession *is* the locus, and only a document needs this.
    pub fn database_at_locus(
        source: DbSource,
        accession: impl Into<String>,
        queried: DateTime<Utc>,
        locus: impl Into<String>,
    ) -> Self {
        Self::Database {
            source,
            accession: accession.into(),
            queried,
            locus: Some(locus.into()),
        }
    }

    pub fn computed(tool: impl Into<String>, version: impl Into<String>, params_hash: u64) -> Self {
        Self::Computed {
            tool: tool.into(),
            version: version.into(),
            params_hash,
        }
    }

    pub fn figure_reading(locus: FigureLocus) -> Self {
        Self::FigureReading {
            locus: Box::new(locus),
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
            Self::FigureReading { .. } => EvidenceTier::FigureReading,
            Self::Inferred { .. } => EvidenceTier::Inferred,
        }
    }

    /// True when a human or model reasoned to this rather than reading it.
    ///
    /// Reports must distinguish stated from inferred; this is that flag.
    pub fn is_inferred(&self) -> bool {
        matches!(self, Self::Inferred { .. })
    }

    /// True when the claim is a model's reading of a figure (`D-068`).
    pub fn is_figure_reading(&self) -> bool {
        matches!(self, Self::FigureReading { .. })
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
                locus,
            } => {
                let at = match locus {
                    Some(l) => format!(", {l}"),
                    None => String::new(),
                };
                format!(
                    "{source:?}:{accession}{at} (retrieved {})",
                    queried.format("%Y-%m-%d")
                )
            }
            Self::Computed {
                tool,
                version,
                params_hash,
            } => format!("{tool} v{version} (params {params_hash:#x})"),
            Self::FigureReading { locus } => {
                let source = match &locus.document {
                    FigureDocument::Pmc { pmid, pmcid } => format!("{pmid} ({pmcid})"),
                    FigureDocument::FreeCopy { pmid, url, version } => {
                        format!("{pmid} ({version} at {url})")
                    }
                };
                format!(
                    "{source}, {} panel {}, read off the figure by a model (image sha256 {})",
                    locus.figure,
                    locus.panel,
                    &locus.image_sha256[..locus.image_sha256.len().min(12)]
                )
            }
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
        assert!(EvidenceTier::Computed > EvidenceTier::FigureReading);
        assert!(EvidenceTier::FigureReading > EvidenceTier::Inferred);
    }

    fn figure_locus() -> FigureLocus {
        // A fixture: the PMID is the nabumetone paper this repository already
        // cites; the PMCID, panel and hash are made up for the test.
        FigureLocus {
            document: FigureDocument::Pmc {
                pmid: Pmid::new(22028826).unwrap(),
                pmcid: "PMC0000000".into(),
            },
            figure: "fig2".into(),
            panel: "A".into(),
            image_url: "https://example.org/fig2.jpg".into(),
            image_sha256: "ab".repeat(32),
        }
    }

    #[test]
    fn a_figure_reading_sits_below_every_checkable_tier_and_stays_there() {
        let p = Provenance::figure_reading(figure_locus());
        assert_eq!(p.tier(), EvidenceTier::FigureReading);
        assert!(p.tier() < EvidenceTier::Primary);
        assert!(p.is_figure_reading());
        assert!(!p.is_inferred());
        // A round trip keeps the tier: serialisation is not a transition.
        let back: Provenance = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(back.tier(), EvidenceTier::FigureReading);
        let cite = p.citation();
        assert!(
            cite.contains("PMID:22028826") && cite.contains("panel A"),
            "{cite}"
        );
        assert!(cite.contains("read off the figure by a model"), "{cite}");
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

        // A claim read out of a document names the page as well (`D-079`).
        // Without this, the one measurement the CDKL5 anchor rests on cited a
        // dataset accession no reader could open.
        let doc = Provenance::database_at_locus(
            DbSource::Other("Rarebase".into()),
            "Rarebase:NGN2-CDKL2-Allopurinol-2.53x-q0.059",
            when(),
            "data/some-screen.pdf, Figure 1 caption",
        );
        assert_eq!(doc.tier(), EvidenceTier::Database);
        assert_eq!(
            doc.citation(),
            "Other(\"Rarebase\"):Rarebase:NGN2-CDKL2-Allopurinol-2.53x-q0.059, \
             data/some-screen.pdf, Figure 1 caption (retrieved 2026-10-17)"
        );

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
