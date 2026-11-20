//! Recording a run into the evidence store (`D-069`), with its inputs, its
//! request counts and each case's Layer 1 report (schema 3).

use crate::InputSpec;
use anyhow::Result;
use dr_layer1::Layer1Report;
use dr_layer3::Layer3Report;
use dr_sources::http::TrafficCounts;
use dr_store::{EvidenceStore, RunId, RunMeta, TrafficRecord};
use std::path::Path;

/// Where a run's reports go. A state rather than an `Option`, so "nothing was
/// recorded" and "the run was not asked to record" stay different (`D-023`).
pub enum Recording {
    Off,
    On { store: EvidenceStore, run: RunId },
}

impl Recording {
    /// Begin recording to `store`, or record nothing when it is `None`.
    pub async fn begin(
        store: Option<&Path>,
        spec: &InputSpec,
        command: String,
        weights: &dr_rank::WeightVector,
    ) -> Result<Self> {
        let Some(path) = store else {
            return Ok(Self::Off);
        };
        let store = EvidenceStore::open(path).await?;
        let now = chrono::Utc::now();
        let run = store
            .begin_run(&RunMeta {
                started_at: now,
                command,
                dr_version: env!("CARGO_PKG_VERSION").to_string(),
                cache_dir: spec.cache.display().to_string(),
                cache_date: now.date_naive(),
                arm: spec.evidence.arm(),
                weights: weights.clone(),
                inputs: Some(spec.to_json()),
            })
            .await?;
        Ok(Self::On { store, run })
    }

    pub fn run_id(&self) -> Option<RunId> {
        match self {
            Self::On { run, .. } => Some(*run),
            Self::Off => None,
        }
    }

    pub fn store_path(&self) -> Option<&Path> {
        match self {
            Self::On { store, .. } => Some(store.path()),
            Self::Off => None,
        }
    }

    /// Record one case. A write that fails fails the run: a run asked to
    /// record that silently did not would leave a store that looks complete.
    pub async fn case(
        &self,
        entry_id: Option<&str>,
        report: &Layer3Report,
        layer1: Option<&Layer1Report>,
    ) -> Result<()> {
        if let Self::On { store, run } = self {
            let rec = store.record_case(*run, entry_id, report).await?;
            if let Some(l1) = layer1 {
                store.attach_layer1(rec.case_report_id, l1).await?;
            }
        }
        Ok(())
    }

    pub async fn failure(&self, entry_id: Option<&str>, case_id: &str, error: &str) -> Result<()> {
        if let Self::On { store, run } = self {
            store
                .record_case_failure(*run, entry_id, case_id, error)
                .await?;
        }
        Ok(())
    }

    /// Mark the run finished with its request counts. A run that never gets
    /// here -- cancelled or crashed -- keeps no finish time and no counts,
    /// and reads back as stopped part-way.
    pub async fn finish(&self, traffic: TrafficCounts) -> Result<()> {
        if let Self::On { store, run } = self {
            store
                .record_traffic(
                    *run,
                    &TrafficRecord {
                        cached: traffic.cache_hits,
                        live: traffic.live_fetches,
                        absent: traffic.absent,
                        failed: traffic.failures,
                    },
                )
                .await?;
            store.finish_run(*run, chrono::Utc::now()).await?;
        }
        Ok(())
    }
}
