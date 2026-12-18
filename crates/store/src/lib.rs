//! The evidence store (`OQ-7`, `D-069`): every Layer 3 report a run produces,
//! kept in one SQLite file and queryable by citation, gene and compound.
//!
//! The `(source, query, date)` cache makes a run reproducible. It holds raw
//! responses, so it cannot answer a question asked of past runs: which
//! candidates rested on a PMID, or what was emitted for a gene before the
//! scorer changed. The store holds the derived records instead. It is a sink:
//! nothing the pipeline scores is ever read back from it, so it cannot change
//! what a run emits.
//!
//! What it holds, per case report:
//! - the full report as JSON, so nothing the report carried is lost;
//! - one row per candidate, emitted or withheld, with its compound and target
//!   accessions, regulatory status and the state of all four slots;
//! - one row per citation: each emitted slot's provenance, Slot 4's supporting
//!   records, and every counter-evidence record;
//! - every name a recorded gene has carried, so a query by a retired symbol
//!   finds the gene's rows (invariant 3).
//!
//! A withheld candidate's slot evidence is not on `WithheldCandidate`, so its
//! citations are its counter-evidence only. A PMID query therefore answers
//! "what was emitted on this paper" completely and "what was withheld on it"
//! only where the paper was counter-evidence.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use chrono::{DateTime, NaiveDate, Utc};
use dr_core::candidate::SlotState;
use dr_core::compound::CompoundRef;
use dr_core::gene::GeneRef;
use dr_core::provenance::Provenance;
use dr_layer3::{Layer3Report, VerifiedCandidate, WithheldCandidate};
use serde::{Deserialize, Serialize};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePool, SqlitePoolOptions};
use sqlx::{Row, Sqlite, Transaction};

/// The schema this build writes and reads. A store written by a later schema
/// is refused rather than read, because a column this build does not know
/// would be silently dropped from every answer.
///
/// Version 2 adds `runs.arm` and `runs.weights` (`D-072`). Version 1 recorded
/// both only inside `command`, as free text, so the one question this
/// repository asks of every figure it quotes -- which arm, and on what scale
/// -- could be answered about a stored run only by parsing a command line. A
/// store written by version 1 is refused rather than migrated: its runs do not
/// carry the columns, and filling them in from the command string would be
/// inferring a provenance rather than reading one.
pub const SCHEMA_VERSION: i64 = 3;

const SCHEMA: &str = r#"
CREATE TABLE runs (
    id          INTEGER PRIMARY KEY,
    started_at  TEXT NOT NULL,
    finished_at TEXT,
    command     TEXT NOT NULL,
    dr_version  TEXT NOT NULL,
    cache_dir   TEXT NOT NULL,
    cache_date  TEXT NOT NULL,
    -- Which arm the run was in (`D-044`), as a value and not as a substring of
    -- `command`: "quote which arm any anchor number came from" is the rule
    -- this repository repeats most, and a store that cannot be queried by arm
    -- cannot enforce it.
    arm         TEXT NOT NULL CHECK (arm IN ('curated', 'blinded')),
    -- The weight vector every composite in the run's reports is a share of,
    -- as the JSON `dr_rank::WeightVector` serializes to, basis included.
    weights     TEXT NOT NULL,
    -- Schema 3. The run's optional inputs as the caller described them (JSON),
    -- so a run can be repeated with the same inputs and a reader can see which
    -- were loaded without parsing `command`. NULL means the writer did not
    -- describe them, which reads back as "not recorded" and never as "none".
    inputs      TEXT,
    -- Schema 3. Request counts (cached, live, absent, failed) as JSON. A
    -- comparison between two runs is clean only on one cache date with nothing
    -- failed (`D-032`), and that cannot be checked without them. NULL means
    -- not recorded.
    traffic     TEXT
);
CREATE TABLE case_reports (
    id                     INTEGER PRIMARY KEY,
    run_id                 INTEGER NOT NULL REFERENCES runs(id),
    entry_id               TEXT,
    case_id                TEXT NOT NULL,
    status                 TEXT NOT NULL CHECK (status IN ('ran', 'failed')),
    error                  TEXT,
    disease_gene_symbol    TEXT,
    disease_gene_accession TEXT,
    layer1_targets         INTEGER,
    targets_examined       INTEGER,
    emitted                INTEGER,
    withheld               INTEGER,
    report_json            TEXT,
    -- Schema 3. The case's Layer 1 report (JSON), which the Layer 3 report does
    -- not carry. NULL means not recorded.
    layer1_json            TEXT
);
CREATE TABLE candidates (
    id                 INTEGER PRIMARY KEY,
    case_report_id     INTEGER NOT NULL REFERENCES case_reports(id),
    outcome            TEXT NOT NULL CHECK (outcome IN ('emitted', 'withheld')),
    compound_name      TEXT NOT NULL,
    compound_accession TEXT,
    regulatory_status  TEXT NOT NULL,
    target_symbol      TEXT NOT NULL,
    target_accession   TEXT NOT NULL,
    source_engine      TEXT NOT NULL,
    slot1              TEXT NOT NULL,
    slot2              TEXT NOT NULL,
    slot3              TEXT NOT NULL,
    slot4              TEXT NOT NULL,
    build_error        TEXT
);
CREATE TABLE citations (
    id           INTEGER PRIMARY KEY,
    candidate_id INTEGER NOT NULL REFERENCES candidates(id),
    role         TEXT NOT NULL,
    tier         TEXT NOT NULL,
    pmid         INTEGER,
    citation     TEXT NOT NULL
);
CREATE TABLE gene_names (
    accession TEXT NOT NULL,
    name      TEXT NOT NULL COLLATE NOCASE,
    is_current INTEGER NOT NULL,
    PRIMARY KEY (accession, name)
);
CREATE INDEX citations_pmid ON citations(pmid);
CREATE INDEX candidates_target ON candidates(target_accession);
CREATE INDEX candidates_compound ON candidates(compound_name COLLATE NOCASE);
CREATE INDEX case_reports_gene ON case_reports(disease_gene_accession);
CREATE INDEX gene_names_name ON gene_names(name);
"#;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("opening evidence store {path}: {source}")]
    Open { path: PathBuf, source: sqlx::Error },
    #[error(
        "evidence store {path} has schema version {found}; this dr reads version {SCHEMA_VERSION}"
    )]
    UnknownSchema { path: PathBuf, found: i64 },
    #[error("evidence store: {0}")]
    Sql(#[from] sqlx::Error),
    #[error("evidence store: serialising a report: {0}")]
    Json(#[from] serde_json::Error),
    #[error("no evidence store at {path}")]
    NoStore { path: PathBuf },
    #[error("not a PMID: {0:?}")]
    NotAPmid(String),
    #[error("evidence store: serialising the run's weight vector: {0}")]
    Weights(serde_json::Error),
    #[error(
        "a run's arm must be recorded as curated or blinded, and this one is `{0}`; \
         a stored run is a figure someone will quote, and `D-044` makes the arm part \
         of what it means"
    )]
    ArmNotRecorded(&'static str),
}

/// The `runs.arm` column value, refusing the one state a stored run may not
/// have.
///
/// [`dr_rank::Arm::NotRecorded`] is honest about a Layer 1 ranking, which the
/// withholding never reached. It is not honest about a Layer 3 run: the arm is
/// always known there -- `Blinded` on every run since `D-099` -- and writing
/// "not recorded" would turn a fact the process holds into a gap in the
/// record. `Curated` is still accepted, because a store holds the runs it was
/// written with.
fn arm_column(arm: dr_rank::Arm) -> Result<&'static str> {
    match arm {
        dr_rank::Arm::Curated => Ok("curated"),
        dr_rank::Arm::Blinded => Ok("blinded"),
        dr_rank::Arm::NotRecorded => Err(StoreError::ArmNotRecorded(arm.as_str())),
    }
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// What a run was: enough to tell two runs apart and to reproduce one.
#[derive(Debug, Clone)]
pub struct RunMeta {
    pub started_at: DateTime<Utc>,
    /// The command line as given, flags included.
    pub command: String,
    pub dr_version: String,
    pub cache_dir: String,
    /// The cache date the run's queries were keyed on (`CacheKey::today`, UTC).
    pub cache_date: NaiveDate,
    /// Whether the run held this project's hand-curated anchor measurements
    /// (`D-044`). Required, not an `Option`: "the arm was not recorded" and
    /// "the run was curated" are different claims and the second is the
    /// default a missing value would silently become.
    pub arm: dr_rank::Arm,
    /// The weight vector the run's composites are shares of (`D-072`).
    pub weights: dr_rank::WeightVector,
    /// The run's optional inputs as JSON, in whatever shape the writer
    /// describes them. `None` is stored as NULL and reads back as "not
    /// recorded", never as "no optional inputs".
    pub inputs: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct RunId(pub i64);

/// What one recorded case report wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct CaseRecord {
    pub case_report_id: i64,
    pub candidates: usize,
    pub citations: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunRow {
    pub run_id: i64,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub command: String,
    pub dr_version: String,
    pub cache_dir: String,
    pub cache_date: String,
    /// `curated` or `blinded` (`D-044`).
    pub arm: String,
    /// The run's weight vector as stored JSON (`D-072`).
    pub weights: String,
    pub cases: i64,
    pub failed_cases: i64,
    pub emitted: i64,
    pub withheld: i64,
    /// The run's inputs as recorded (schema 3); `None` for a run that did not
    /// record them.
    pub inputs: Option<String>,
    /// The run's request counts as recorded (schema 3); `None` when not
    /// recorded.
    pub traffic: Option<TrafficRecord>,
}

/// One candidate as recorded, with the run and case it came from.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CandidateRow {
    pub run_id: i64,
    pub run_started_at: String,
    pub cache_date: String,
    pub case_id: String,
    pub entry_id: Option<String>,
    pub disease_gene_symbol: Option<String>,
    pub outcome: String,
    pub compound_name: String,
    pub compound_accession: Option<String>,
    pub regulatory_status: String,
    pub target_symbol: String,
    pub target_accession: String,
    pub source_engine: String,
    pub slot1: String,
    pub slot2: String,
    pub slot3: String,
    pub slot4: String,
    pub build_error: Option<String>,
}

/// A candidate that cites a PMID, and in which role.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CitationHit {
    pub candidate: CandidateRow,
    pub role: String,
    pub tier: String,
    pub citation: String,
}

/// How a gene query matched, so a hit found through a retired symbol says so.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GeneMatch {
    pub accession: String,
    pub matched_name: String,
    pub is_current_symbol: bool,
}

/// A gene query's answer: which accessions the input resolved to, and every
/// candidate that targets one of them or was produced for a case about one.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GeneAnswer {
    pub matches: Vec<GeneMatch>,
    pub candidates: Vec<CandidateRow>,
}

/// Accepts `38326557` or `PMID:38326557`.
pub fn parse_pmid(input: &str) -> Result<u32> {
    let t = input.trim();
    let digits = t
        .strip_prefix("PMID:")
        .or_else(|| t.strip_prefix("pmid:"))
        .unwrap_or(t)
        .trim();
    match u32::from_str(digits) {
        Ok(n) if n > 0 => Ok(n),
        _ => Err(StoreError::NotAPmid(input.to_string())),
    }
}

pub struct EvidenceStore {
    pool: SqlitePool,
    path: PathBuf,
}

impl EvidenceStore {
    /// Open a store, creating it with the current schema when the file does
    /// not exist.
    pub async fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let opts = SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true)
            .foreign_keys(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(opts)
            .await
            .map_err(|source| StoreError::Open {
                path: path.clone(),
                source,
            })?;
        let version: i64 = sqlx::query_scalar("PRAGMA user_version")
            .fetch_one(&pool)
            .await?;
        match version {
            0 => {
                let mut tx = pool.begin().await?;
                sqlx::raw_sql(SCHEMA).execute(&mut *tx).await?;
                // Audited for injection, as `sqlx::AssertSqlSafe` requires:
                // the only interpolated value is this crate's own
                // `SCHEMA_VERSION` constant, an `i64` literal in this file.
                // `PRAGMA` takes no bind parameters, so there is no safer
                // form.
                sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
                    "PRAGMA user_version = {SCHEMA_VERSION}"
                )))
                .execute(&mut *tx)
                .await?;
                tx.commit().await?;
            }
            // Schema 2 -> 3 adds three nullable columns and changes no existing
            // row, so a store recorded before them stays readable and its runs
            // read back with their inputs, traffic and Layer 1 report "not
            // recorded" rather than being refused.
            2 => {
                let mut tx = pool.begin().await?;
                sqlx::raw_sql(MIGRATE_2_TO_3).execute(&mut *tx).await?;
                tx.commit().await?;
            }
            SCHEMA_VERSION => {}
            found => return Err(StoreError::UnknownSchema { path, found }),
        }
        Ok(Self { pool, path })
    }

    /// Open a store that must already exist. Queries use this: creating an
    /// empty store to query would answer "nothing recorded" about a path that
    /// was mistyped, which is a claim about our input dressed as a finding.
    pub async fn open_existing(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        if !path.is_file() {
            return Err(StoreError::NoStore {
                path: path.to_path_buf(),
            });
        }
        Self::open(path).await
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub async fn begin_run(&self, meta: &RunMeta) -> Result<RunId> {
        let id = sqlx::query(
            "INSERT INTO runs (started_at, command, dr_version, cache_dir, cache_date, arm, weights,
                               inputs)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(meta.started_at.to_rfc3339())
        .bind(&meta.command)
        .bind(&meta.dr_version)
        .bind(&meta.cache_dir)
        .bind(meta.cache_date.to_string())
        .bind(arm_column(meta.arm)?)
        .bind(serde_json::to_string(&meta.weights).map_err(StoreError::Weights)?)
        .bind(meta.inputs.as_deref())
        .execute(&self.pool)
        .await?
        .last_insert_rowid();
        Ok(RunId(id))
    }

    /// Mark a run finished. A run with no finish time stopped part-way, and
    /// its case reports are the ones it reached.
    pub async fn finish_run(&self, run: RunId, at: DateTime<Utc>) -> Result<()> {
        sqlx::query("UPDATE runs SET finished_at = ? WHERE id = ?")
            .bind(at.to_rfc3339())
            .bind(run.0)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Record one case's Layer 3 report, in one transaction.
    pub async fn record_case(
        &self,
        run: RunId,
        entry_id: Option<&str>,
        report: &Layer3Report,
    ) -> Result<CaseRecord> {
        let json = serde_json::to_string(report)?;
        let mut tx = self.pool.begin().await?;
        let case_report_id = sqlx::query(
            "INSERT INTO case_reports (run_id, entry_id, case_id, status, disease_gene_symbol,
                 disease_gene_accession, layer1_targets, targets_examined, emitted, withheld,
                 report_json)
             VALUES (?, ?, ?, 'ran', ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(run.0)
        .bind(entry_id)
        .bind(&report.case.case_id)
        .bind(report.disease_gene.symbol())
        .bind(report.disease_gene.accession().to_string())
        .bind(report.layer1_targets as i64)
        .bind(report.targets_examined as i64)
        .bind(report.emitted_candidates.len() as i64)
        .bind(report.withheld_candidates.len() as i64)
        .bind(json)
        .execute(&mut *tx)
        .await?
        .last_insert_rowid();

        let mut genes: Vec<&GeneRef> = vec![&report.disease_gene];
        let mut candidates = 0;
        let mut citations = 0;
        for v in &report.emitted_candidates {
            let id = insert_emitted(&mut tx, case_report_id, v).await?;
            candidates += 1;
            citations += insert_emitted_citations(&mut tx, id, v).await?;
            genes.push(v.candidate.target());
        }
        for w in &report.withheld_candidates {
            let id = insert_withheld(&mut tx, case_report_id, w).await?;
            candidates += 1;
            for item in &w.counter_evidence.items {
                insert_citation(&mut tx, id, "counter_evidence", &item.provenance).await?;
                citations += 1;
            }
            genes.push(&w.target);
        }
        insert_gene_names(&mut tx, &genes).await?;
        tx.commit().await?;
        Ok(CaseRecord {
            case_report_id,
            candidates,
            citations,
        })
    }

    /// Record a case that did not produce a report, so a store read later
    /// shows the gap rather than a run that seems to have skipped it.
    pub async fn record_case_failure(
        &self,
        run: RunId,
        entry_id: Option<&str>,
        case_id: &str,
        error: &str,
    ) -> Result<i64> {
        Ok(sqlx::query(
            "INSERT INTO case_reports (run_id, entry_id, case_id, status, error)
             VALUES (?, ?, ?, 'failed', ?)",
        )
        .bind(run.0)
        .bind(entry_id)
        .bind(case_id)
        .bind(error)
        .execute(&self.pool)
        .await?
        .last_insert_rowid())
    }

    /// Every run, newest first.
    pub async fn runs(&self) -> Result<Vec<RunRow>> {
        let rows = sqlx::query(concat!(run_select!(), " GROUP BY r.id ORDER BY r.id DESC"))
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(|r| run_row(&r)).collect())
    }

    /// One run by id, with the same counts [`runs`](Self::runs) reports.
    pub async fn run(&self, run: RunId) -> Result<Option<RunRow>> {
        let row = sqlx::query(concat!(run_select!(), " WHERE r.id = ? GROUP BY r.id"))
            .bind(run.0)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.as_ref().map(run_row))
    }

    /// Record a run's request counts (schema 3). Called once, when the run
    /// ends; a run that stopped part-way has none, which reads back as not
    /// recorded.
    pub async fn record_traffic(&self, run: RunId, traffic: &TrafficRecord) -> Result<()> {
        sqlx::query("UPDATE runs SET traffic = ? WHERE id = ?")
            .bind(serde_json::to_string(traffic)?)
            .bind(run.0)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Attach a case's Layer 1 report to the case report it belongs to
    /// (schema 3). The Layer 3 report does not carry the paralog ranking, so
    /// without this a stored run cannot show it.
    pub async fn attach_layer1(&self, case_report_id: i64, layer1: &impl Serialize) -> Result<()> {
        sqlx::query("UPDATE case_reports SET layer1_json = ? WHERE id = ?")
            .bind(serde_json::to_string(layer1)?)
            .bind(case_report_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Every case report a run wrote, in the order it wrote them.
    pub async fn case_reports(&self, run: RunId) -> Result<Vec<CaseReportRow>> {
        let rows = sqlx::query(
            "SELECT id, entry_id, case_id, status, error, disease_gene_symbol, layer1_targets,
                    targets_examined, emitted, withheld, layer1_json IS NOT NULL AS has_layer1
             FROM case_reports WHERE run_id = ? ORDER BY id",
        )
        .bind(run.0)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .iter()
            .map(|r| CaseReportRow {
                case_report_id: r.get("id"),
                entry_id: r.get("entry_id"),
                case_id: r.get("case_id"),
                ran: r.get::<String, _>("status") == "ran",
                error: r.get("error"),
                disease_gene_symbol: r.get("disease_gene_symbol"),
                layer1_targets: r.get("layer1_targets"),
                targets_examined: r.get("targets_examined"),
                emitted: r.get("emitted"),
                withheld: r.get("withheld"),
                has_layer1: r.get::<i64, _>("has_layer1") != 0,
            })
            .collect())
    }

    /// The Layer 1 report attached to a case report, if one was recorded.
    pub async fn layer1_json(&self, case_report_id: i64) -> Result<Option<String>> {
        Ok(
            sqlx::query_scalar("SELECT layer1_json FROM case_reports WHERE id = ?")
                .bind(case_report_id)
                .fetch_optional(&self.pool)
                .await?
                .flatten(),
        )
    }

    /// The distinct PMIDs a run's recorded candidates cite, ascending. As
    /// partial as [`Self::by_pmid`] for withheld candidates, which carry only
    /// their counter-evidence citations.
    pub async fn cited_pmids(&self, run: RunId) -> Result<Vec<u32>> {
        let rows: Vec<i64> = sqlx::query_scalar(
            "SELECT DISTINCT ct.pmid FROM citations ct
             JOIN candidates k ON k.id = ct.candidate_id
             JOIN case_reports c ON c.id = k.case_report_id
             WHERE c.run_id = ? AND ct.pmid IS NOT NULL
             ORDER BY ct.pmid",
        )
        .bind(run.0)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .filter_map(|p| u32::try_from(p).ok())
            .collect())
    }

    /// Every recorded candidate that cites `pmid`, newest run first.
    pub async fn by_pmid(&self, pmid: u32) -> Result<Vec<CitationHit>> {
        let sql = format!(
            "{CANDIDATE_SELECT}, ct.role, ct.tier, ct.citation
             {CANDIDATE_FROM} JOIN citations ct ON ct.candidate_id = k.id
             WHERE ct.pmid = ?
             ORDER BY r.id DESC, k.id, ct.id"
        );
        // Audited: the only interpolated values are this file's own
        // `const` SQL fragments. Every caller-supplied value is bound.
        let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(i64::from(pmid))
            .fetch_all(&self.pool)
            .await?;
        Ok(rows
            .iter()
            .map(|r| CitationHit {
                candidate: candidate_row(r),
                role: r.get("role"),
                tier: r.get("tier"),
                citation: r.get("citation"),
            })
            .collect())
    }

    /// Candidates targeting the gene, or produced for a case about it. The
    /// input is matched against accessions and against every name a recorded
    /// gene has carried; the answer says which.
    pub async fn by_gene(&self, input: &str) -> Result<GeneAnswer> {
        let input = input.trim();
        let to_match = |r: &sqlx::sqlite::SqliteRow| GeneMatch {
            accession: r.get("accession"),
            matched_name: r.get("name"),
            is_current_symbol: r.get::<i64, _>("is_current") != 0,
        };
        // An accession names one gene: report it once, under its current
        // symbol. A name may belong to several genes, current or retired.
        let by_accession: Vec<GeneMatch> = sqlx::query(
            "SELECT accession, name, is_current FROM gene_names
             WHERE accession = ? ORDER BY is_current DESC, name LIMIT 1",
        )
        .bind(input)
        .fetch_all(&self.pool)
        .await?
        .iter()
        .map(to_match)
        .collect();
        let matches = if by_accession.is_empty() {
            sqlx::query(
                "SELECT accession, name, is_current FROM gene_names
                 WHERE name = ? COLLATE NOCASE ORDER BY accession",
            )
            .bind(input)
            .fetch_all(&self.pool)
            .await?
            .iter()
            .map(to_match)
            .collect()
        } else {
            by_accession
        };
        let accessions: BTreeSet<&str> = matches.iter().map(|m| m.accession.as_str()).collect();
        if accessions.is_empty() {
            return Ok(GeneAnswer {
                matches,
                candidates: Vec::new(),
            });
        }
        // One query over every accession the name resolved to, rather than one
        // query each. A candidate whose target is one of them and whose case
        // is about another satisfies both, and querying per accession returned
        // it once per match: 16 recorded candidates came back as 27 rows. A
        // store that answers "which candidates rested on this" by a count that
        // double-counts is the population error of `D-019`, and it looks like
        // a finding rather than a defect.
        //
        // Deduplicating by the selected columns would be wrong in the other
        // direction: two genuinely distinct records for the same pair in one
        // case are real (Engine S records one per signature), so they must
        // both survive. The `IN` keeps row identity instead.
        let holes = vec!["?"; accessions.len()].join(", ");
        let sql = format!(
            "{CANDIDATE_SELECT} {CANDIDATE_FROM}
             WHERE k.target_accession IN ({holes}) OR c.disease_gene_accession IN ({holes})
             ORDER BY r.id DESC, k.id"
        );
        // Audited: the interpolated values are this file's own `const` SQL
        // fragments and `holes`, a list of `?` placeholders whose length comes
        // from `accessions.len()`. The accessions themselves are bound below.
        let mut q = sqlx::query(sqlx::AssertSqlSafe(sql));
        for acc in accessions.iter().chain(accessions.iter()) {
            q = q.bind(*acc);
        }
        let rows = q.fetch_all(&self.pool).await?;
        Ok(GeneAnswer {
            matches,
            candidates: rows.iter().map(candidate_row).collect(),
        })
    }

    /// Candidates whose compound is `name` or carries accession `name`.
    pub async fn by_compound(&self, name: &str) -> Result<Vec<CandidateRow>> {
        let sql = format!(
            "{CANDIDATE_SELECT} {CANDIDATE_FROM}
             WHERE k.compound_name = ?1 COLLATE NOCASE OR k.compound_accession = ?1
             ORDER BY r.id DESC, k.id"
        );
        // Audited: the only interpolated values are this file's own
        // `const` SQL fragments. Every caller-supplied value is bound.
        let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(name.trim())
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.iter().map(candidate_row).collect())
    }

    /// What personal detail about a case this store holds, per case report.
    ///
    /// The store is the artifact someone would hand to a collaborator: one
    /// file, every run, every report verbatim. `report_json` embeds the whole
    /// `CaseInput`, and `cases/cdkl5_n1.yaml` is a real N=1 patient -- sex,
    /// age at onset, nine HPO accessions, seven failed antiepileptics. Nothing
    /// in this system has ever said so out loud at the point where the file is
    /// about to be shared.
    ///
    /// This is that instrument and deliberately only that. It does not redact,
    /// filter or gate: who may read a store is an access-control question that
    /// needs the Foundation's requirement before it is built (`OQ-32`), and
    /// building a control to a guessed requirement is the product this
    /// repository is told not to build. What it does is turn "a check nobody
    /// ran" into "a check whose outcome reaches the reader", which is the
    /// failure class `CLAUDE.md` lists eleven instances of.
    pub async fn disclosure(&self) -> Result<Vec<CaseDisclosure>> {
        let rows = sqlx::query(
            "SELECT c.id, c.run_id, c.case_id, c.entry_id, c.report_json
             FROM case_reports c ORDER BY c.run_id DESC, c.id",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .iter()
            .map(|r| {
                let json: Option<String> = r.get("report_json");
                // `Layer3Report.case` is the whole `CaseInput`, at the top
                // level of the stored JSON.
                let case = json
                    .as_deref()
                    .and_then(|j| serde_json::from_str::<serde_json::Value>(j).ok())
                    .and_then(|v| v.get("case").cloned());
                let mut personal_fields = Vec::new();
                let mut diagnosis_fields = Vec::new();
                let mut hpo = 0usize;
                let mut treatments = 0usize;
                let mut medications = 0usize;
                if let Some(c) = case.as_ref() {
                    // Optional on `CaseInput`, so presence is a fact about
                    // this case rather than about the schema.
                    for name in ["sex", "age_at_onset", "variant_hgvs"] {
                        if c.get(name).is_some_and(|v| !v.is_null()) {
                            personal_fields.push(name.to_string());
                        }
                    }
                    // `gene_symbol`, `disease_name`, `consequence` and
                    // `zygosity` are NOT `Option` on `CaseInput`, so they are
                    // present on every readable report by construction and
                    // cannot discriminate between rows. Reported separately
                    // for exactly that reason -- mixed in with the optional
                    // fields they made `holds_personal_detail` identically
                    // true, so the line a person reads before sharing the file
                    // counted readable reports.
                    for name in [
                        "gene_symbol",
                        "disease_name",
                        "disease_id",
                        "consequence",
                        "zygosity",
                    ] {
                        if c.get(name).is_some_and(|v| !v.is_null()) {
                            diagnosis_fields.push(name.to_string());
                        }
                    }
                    hpo = array_len(c, "phenotypes_hpo");
                    treatments = array_len(c, "prior_treatments");
                    medications = array_len(c, "current_medications_rxnorm");
                }
                CaseDisclosure {
                    case_report_id: r.get("id"),
                    run_id: r.get("run_id"),
                    case_id: r.get("case_id"),
                    entry_id: r.get("entry_id"),
                    // A report that could not be parsed is reported as
                    // unreadable, never as empty: "we did not look" and "there
                    // is nothing there" are different claims (`D-023`).
                    case_recorded: case.is_some(),
                    personal_fields,
                    diagnosis_fields,
                    hpo_terms: hpo,
                    prior_treatments: treatments,
                    current_medications: medications,
                }
            })
            .collect())
    }

    /// The stored report for one case report, exactly as recorded.
    pub async fn report_json(&self, case_report_id: i64) -> Result<Option<String>> {
        Ok(
            sqlx::query_scalar("SELECT report_json FROM case_reports WHERE id = ?")
                .bind(case_report_id)
                .fetch_optional(&self.pool)
                .await?
                .flatten(),
        )
    }
}

const MIGRATE_2_TO_3: &str = r#"
ALTER TABLE runs ADD COLUMN inputs TEXT;
ALTER TABLE runs ADD COLUMN traffic TEXT;
ALTER TABLE case_reports ADD COLUMN layer1_json TEXT;
PRAGMA user_version = 3;
"#;

/// The one query a run row is read with, so `runs()` and `run()` cannot
/// drift apart. A macro rather than a `const` because `concat!` takes only
/// literals, and a `&'static str` is what `sqlx` accepts without an audit.
macro_rules! run_select {
    () => {
        "SELECT r.id, r.started_at, r.finished_at, r.command, r.dr_version, r.cache_dir,
                r.cache_date, r.arm, r.weights, r.inputs, r.traffic,
                COUNT(c.id) AS cases,
                COALESCE(SUM(c.status = 'failed'), 0) AS failed_cases,
                COALESCE(SUM(c.emitted), 0) AS emitted,
                COALESCE(SUM(c.withheld), 0) AS withheld
         FROM runs r LEFT JOIN case_reports c ON c.run_id = r.id"
    };
}
use run_select;

fn run_row(r: &sqlx::sqlite::SqliteRow) -> RunRow {
    let traffic: Option<String> = r.get("traffic");
    RunRow {
        run_id: r.get("id"),
        started_at: r.get("started_at"),
        finished_at: r.get("finished_at"),
        command: r.get("command"),
        dr_version: r.get("dr_version"),
        cache_dir: r.get("cache_dir"),
        cache_date: r.get("cache_date"),
        arm: r.get("arm"),
        weights: r.get("weights"),
        cases: r.get("cases"),
        failed_cases: r.get("failed_cases"),
        emitted: r.get("emitted"),
        withheld: r.get("withheld"),
        inputs: r.get("inputs"),
        // A traffic column this build cannot parse reads as not recorded:
        // the counts are an instrument about the run, and a wrong one would
        // let a dirty comparison pass as clean.
        traffic: traffic.and_then(|t| serde_json::from_str(&t).ok()),
    }
}

/// A run's request counts, as [`EvidenceStore::record_traffic`] stores them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrafficRecord {
    pub cached: u64,
    pub live: u64,
    /// Answered "no such record" -- a 404 is an answer, not a failure (`D-054`).
    pub absent: u64,
    pub failed: u64,
}

/// One case report a run wrote, without its report body.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CaseReportRow {
    pub case_report_id: i64,
    pub entry_id: Option<String>,
    pub case_id: String,
    /// False for a case that failed and produced no report.
    pub ran: bool,
    pub error: Option<String>,
    pub disease_gene_symbol: Option<String>,
    pub layer1_targets: Option<i64>,
    pub targets_examined: Option<i64>,
    pub emitted: Option<i64>,
    pub withheld: Option<i64>,
    /// Whether a Layer 1 report is attached (schema 3).
    pub has_layer1: bool,
}

/// What one stored case report holds about the person it is about.
///
/// Counts and field names, never values: an instrument that printed the
/// detail in order to warn about the detail would be the thing it warns about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CaseDisclosure {
    pub case_report_id: i64,
    pub run_id: i64,
    pub case_id: String,
    pub entry_id: Option<String>,
    /// False when the row has no readable report, so a row of zeroes below is
    /// never mistaken for a case with nothing in it.
    pub case_recorded: bool,
    /// Optional person-describing fields this case actually carries.
    ///
    /// Only fields that are `Option` on `CaseInput`, so an absence here is a
    /// fact about the case. This is what
    /// [`holds_personal_detail`](Self::holds_personal_detail) keys on.
    pub personal_fields: Vec<String>,
    /// The diagnosis fields, which every readable report carries.
    ///
    /// Reported and never counted toward
    /// [`holds_personal_detail`](Self::holds_personal_detail), because
    /// `gene_symbol`, `disease_name`, `consequence` and `zygosity` are required
    /// on `CaseInput` and so are present on every row by construction -- a
    /// predicate including them answers "is this report readable". For an N=1
    /// rare monogenic case the diagnosis is identifying on its own, which is
    /// why it is printed rather than dropped; it just cannot tell two rows
    /// apart. See [`identifies_a_diagnosis`](Self::identifies_a_diagnosis).
    pub diagnosis_fields: Vec<String>,
    pub hpo_terms: usize,
    pub prior_treatments: usize,
    pub current_medications: usize,
}

impl CaseDisclosure {
    /// Does this row hold person-describing detail beyond the diagnosis?
    ///
    /// Sex, age at onset, a variant, clinical findings, treatment history.
    /// Deliberately not the diagnosis fields: see
    /// [`diagnosis_fields`](Self::diagnosis_fields).
    pub fn holds_personal_detail(&self) -> bool {
        !self.personal_fields.is_empty()
            || self.hpo_terms > 0
            || self.prior_treatments > 0
            || self.current_medications > 0
    }

    /// Does this row name a gene and a disease?
    ///
    /// True of every readable report. Worth printing next to the count above,
    /// because "no personal detail" must not be read as "safe to share": a
    /// gene plus a rare disease plus one case is a person.
    pub fn identifies_a_diagnosis(&self) -> bool {
        self.case_recorded && !self.diagnosis_fields.is_empty()
    }
}

fn array_len(case: &serde_json::Value, field: &str) -> usize {
    case.get(field)
        .and_then(|v| v.as_array())
        .map(|a| a.len())
        .unwrap_or(0)
}

const CANDIDATE_SELECT: &str = "SELECT r.id AS run_id, r.started_at AS run_started_at,
    r.cache_date, c.case_id, c.entry_id, c.disease_gene_symbol, k.outcome, k.compound_name,
    k.compound_accession, k.regulatory_status, k.target_symbol, k.target_accession,
    k.source_engine, k.slot1, k.slot2, k.slot3, k.slot4, k.build_error";
const CANDIDATE_FROM: &str = "FROM candidates k
    JOIN case_reports c ON c.id = k.case_report_id
    JOIN runs r ON r.id = c.run_id";

fn candidate_row(r: &sqlx::sqlite::SqliteRow) -> CandidateRow {
    CandidateRow {
        run_id: r.get("run_id"),
        run_started_at: r.get("run_started_at"),
        cache_date: r.get("cache_date"),
        case_id: r.get("case_id"),
        entry_id: r.get("entry_id"),
        disease_gene_symbol: r.get("disease_gene_symbol"),
        outcome: r.get("outcome"),
        compound_name: r.get("compound_name"),
        compound_accession: r.get("compound_accession"),
        regulatory_status: r.get("regulatory_status"),
        target_symbol: r.get("target_symbol"),
        target_accession: r.get("target_accession"),
        source_engine: r.get("source_engine"),
        slot1: r.get("slot1"),
        slot2: r.get("slot2"),
        slot3: r.get("slot3"),
        slot4: r.get("slot4"),
        build_error: r.get("build_error"),
    }
}

/// The regulatory status's own tag (`approved`, `unresolved`, ...).
fn status_tag(c: &CompoundRef) -> Result<String> {
    let v = serde_json::to_value(c.status())?;
    Ok(v.get("status")
        .and_then(|s| s.as_str())
        .unwrap_or("unknown")
        .to_string())
}

fn tier_tag(p: &Provenance) -> Result<String> {
    let v = serde_json::to_value(p.tier())?;
    Ok(v.as_str()
        .map(str::to_string)
        .unwrap_or_else(|| format!("{:?}", p.tier()).to_lowercase()))
}

/// The PMID this record *is*, when it is a paper.
///
/// Exhaustive and deliberately not a search for a `pmid` field anywhere in the
/// serialised form. Two reasons, and the second is why the match has no arm
/// for the rest:
///
/// - "the paper this claim came from" and "a PMID mentioned somewhere inside
///   this record" are different claims. A variant that cited a *contradicting*
///   paper would be indexed by a search as though the claim rested on it.
/// - a new `Provenance` variant must not quietly inherit a guess. Adding one
///   stops this compiling, which makes someone decide whether it names a paper
///   — the same reason the slot and tissue types are states rather than
///   `Option`s (`D-023`, `D-037`).
///
/// `Database` is not a PMID even when its accession looks like one: PubTator's
/// accession here is the query URL, and a lookup is not a reading.
fn pmid_of(p: &Provenance) -> Option<i64> {
    match p {
        Provenance::Primary { pmid, .. } => Some(i64::from(pmid.get())),
        // A figure reading is a reading *of that paper* (`D-068`): the number
        // was taken off one of its figures, so a candidate resting on it did
        // rest on the paper, and a `pmid` query that omitted it would
        // understate what the paper carried. The tier stays `FigureReading`
        // and never becomes `Primary` -- indexing is not promotion, and the
        // `tier` column keeps them apart for a reader.
        Provenance::FigureReading { locus } => Some(i64::from(locus.document.pmid().get())),
        Provenance::Database { .. } | Provenance::Computed { .. } | Provenance::Inferred { .. } => {
            None
        }
    }
}

/// One candidate row before it is written.
struct NewCandidate<'a> {
    outcome: &'a str,
    compound: &'a CompoundRef,
    target: &'a GeneRef,
    source_engine: &'a str,
    slots: [String; 4],
    build_error: Option<&'a str>,
}

async fn insert_candidate(
    tx: &mut Transaction<'_, Sqlite>,
    case_report_id: i64,
    c: NewCandidate<'_>,
) -> Result<i64> {
    let [s1, s2, s3, s4] = c.slots;
    Ok(sqlx::query(
        "INSERT INTO candidates (case_report_id, outcome, compound_name, compound_accession,
             regulatory_status, target_symbol, target_accession, source_engine,
             slot1, slot2, slot3, slot4, build_error)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(case_report_id)
    .bind(c.outcome)
    .bind(c.compound.name())
    .bind(c.compound.accession().map(|a| a.to_string()))
    .bind(status_tag(c.compound)?)
    .bind(c.target.symbol())
    .bind(c.target.accession().to_string())
    .bind(c.source_engine)
    .bind(s1)
    .bind(s2)
    .bind(s3)
    .bind(s4)
    .bind(c.build_error)
    .execute(&mut **tx)
    .await?
    .last_insert_rowid())
}

async fn insert_emitted(
    tx: &mut Transaction<'_, Sqlite>,
    case_report_id: i64,
    v: &VerifiedCandidate,
) -> Result<i64> {
    // All four Filled is not an assumption about this record: `build()`
    // refuses to produce a `Candidate` unless every slot is `Filled`
    // (invariant 1, `D-037`), so an emitted candidate cannot be in another
    // state. The withheld path below reads its states, because those vary.
    let filled = || SlotState::Filled.to_string();
    insert_candidate(
        tx,
        case_report_id,
        NewCandidate {
            outcome: "emitted",
            compound: v.candidate.compound(),
            target: v.candidate.target(),
            source_engine: &v.source_engine,
            slots: [filled(), filled(), filled(), filled()],
            build_error: None,
        },
    )
    .await
}

async fn insert_withheld(
    tx: &mut Transaction<'_, Sqlite>,
    case_report_id: i64,
    w: &WithheldCandidate,
) -> Result<i64> {
    let s = &w.slots;
    insert_candidate(
        tx,
        case_report_id,
        NewCandidate {
            outcome: "withheld",
            compound: &w.compound_ref,
            target: &w.target,
            source_engine: &w.source_engine,
            slots: [
                s.target_justification.to_string(),
                s.compound_to_target.to_string(),
                s.tissue_context.to_string(),
                s.safety_direction.to_string(),
            ],
            build_error: Some(&w.build_error),
        },
    )
    .await
}

async fn insert_emitted_citations(
    tx: &mut Transaction<'_, Sqlite>,
    candidate_id: i64,
    v: &VerifiedCandidate,
) -> Result<usize> {
    let c = &v.candidate;
    let mut records: Vec<(&str, &Provenance)> = vec![
        (
            "slot1_target_justification",
            &c.target_justification().provenance,
        ),
        (
            "slot2_compound_to_target",
            c.compound_to_target().provenance(),
        ),
        ("slot3_tissue_context", &c.tissue_context().provenance),
    ];
    records.extend(
        c.safety()
            .supporting
            .iter()
            .map(|e| ("slot4_safety_direction", &e.provenance)),
    );
    records.extend(
        v.counter_evidence
            .items
            .iter()
            .map(|i| ("counter_evidence", &i.provenance)),
    );
    for (role, p) in &records {
        insert_citation(tx, candidate_id, role, p).await?;
    }
    Ok(records.len())
}

async fn insert_citation(
    tx: &mut Transaction<'_, Sqlite>,
    candidate_id: i64,
    role: &str,
    p: &Provenance,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO citations (candidate_id, role, tier, pmid, citation) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(candidate_id)
    .bind(role)
    .bind(tier_tag(p)?)
    .bind(pmid_of(p))
    .bind(p.citation())
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn insert_gene_names(tx: &mut Transaction<'_, Sqlite>, genes: &[&GeneRef]) -> Result<()> {
    let mut seen = BTreeSet::new();
    for g in genes {
        let acc = g.accession().to_string();
        let names = std::iter::once((g.symbol(), true))
            .chain(g.prior_symbols().iter().map(|s| (s.as_str(), false)));
        for (name, current) in names {
            if !seen.insert((acc.clone(), name.to_ascii_uppercase())) {
                continue;
            }
            // A name recorded as current once stays current: a later report
            // listing it as prior does not demote it, and vice versa the
            // upsert promotes.
            sqlx::query(
                "INSERT INTO gene_names (accession, name, is_current) VALUES (?, ?, ?)
                 ON CONFLICT (accession, name) DO UPDATE
                 SET is_current = MAX(is_current, excluded.is_current)",
            )
            .bind(&acc)
            .bind(name)
            .bind(i64::from(current))
            .execute(&mut **tx)
            .await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A citation is indexed by the paper it *is*, not by a number that
    /// happens to appear inside it. PubTator's `Database` accession is the
    /// query URL, and even when a database accession is literally a PMID, a
    /// lookup is not a reading of that paper.
    #[test]
    fn only_a_primary_record_is_indexed_as_a_paper() {
        use dr_core::ids::EvidenceId;
        use dr_core::provenance::DbSource;

        let primary = Provenance::primary(dr_core::ids::Pmid::new(38326557).unwrap(), None);
        assert_eq!(pmid_of(&primary), Some(38326557));

        for p in [
            Provenance::database(DbSource::PubTator, "38326557", chrono::Utc::now()),
            Provenance::computed("foldseek", "9.0", 1),
            Provenance::inferred(vec![EvidenceId::new("e1").unwrap()], "reasoned"),
        ] {
            assert_eq!(pmid_of(&p), None, "{p:?} is not a paper this claim read");
        }
    }

    #[test]
    fn a_pmid_is_read_with_or_without_its_prefix_and_nothing_else_is() {
        assert_eq!(parse_pmid("38326557").unwrap(), 38326557);
        assert_eq!(parse_pmid(" PMID:38326557 ").unwrap(), 38326557);
        assert!(parse_pmid("PMC10689064").is_err());
        assert!(parse_pmid("0").is_err());
        assert!(parse_pmid("").is_err());
    }
}
