//! `D-068`: Engine L reads a figure whose legend names the pair only under
//! the figure route, reports the reading on the funnel, and lets it fill
//! Slot 2 only once the figure reader's trust is measured and clears the bar.
//! The fill then sits at the figure tier, never at `Primary`.
//!
//! SYNTHETIC FIXTURES. The paper, PMCID, compound, MeSH id, gene, image and
//! reading are made up for this test and describe no real measurement. Every
//! response is seeded into the cache under the key the route asks for, so
//! nothing here reaches the network.

use chrono::NaiveDate;
use dr_core::Pmid;
use dr_core::evidence::Direction;
use dr_core::provenance::{DbSource, EvidenceTier};
use dr_layer2::extract::{ExtractionRoute, read_pair};
use dr_layer2::figure::{FigureReader, FigureRoute, FigureTrust, FigureTrustScore, PrecisionBar};
use dr_sources::bioc::GeneVocabulary;
use dr_sources::figures::{self, FigureRequest};
use dr_sources::free_copy::{ChemicalNames, FreeCopyRoute};
use dr_sources::{Cache, CacheKey, Fetcher, pubtator};
use serde_json::json;
use tempfile::TempDir;

const PMID: u32 = 1;
const LEGEND: &str = "Figure 2. compoundx raises GENE1. (A) GENE1 mRNA in C2C12 myotubes treated for 24 h. (B) Viability.";
const FILE: &str = "fixture.g002.gif";
const IMAGE: &[u8] = b"GIF89a fixture image bytes";

fn export() -> String {
    let results = "We treated C2C12 myotubes with compoundx and measured GENE1.";
    let fig_offset = results.len() + 1;
    let chem_at = LEGEND.find("compoundx").unwrap();
    let gene_at = LEGEND.find("GENE1").unwrap();
    json!({ "PubTator3": [{
        "pmid": PMID,
        "pmcid": "PMC1",
        "passages": [
            {
                "infons": { "section_type": "RESULTS", "type": "paragraph" },
                "offset": 0,
                "text": results,
                "annotations": []
            },
            {
                "infons": { "section_type": "FIG", "type": "fig_caption", "id": "fig2", "file": FILE },
                "offset": fig_offset,
                "text": LEGEND,
                "annotations": [
                    {
                        "infons": { "type": "Chemical", "identifier": "MESH:D000001" },
                        "text": "compoundx",
                        "locations": [{ "offset": fig_offset + chem_at, "length": 9 }]
                    },
                    {
                        "infons": { "type": "Gene", "identifier": "7402" },
                        "text": "GENE1",
                        "locations": [{ "offset": fig_offset + gene_at, "length": 5 }]
                    }
                ]
            }
        ]
    }]})
    .to_string()
}

fn reading_envelope() -> String {
    let reading = json!({
        "supports_effect_size": true,
        "panel": "A",
        "agent": "compoundx",
        "agent_is_a_compound": true,
        "measured_entity": "GENE1 mRNA",
        "measured_entity_is_the_gene_product": true,
        "axis_quantity": "Relative GENE1 mRNA",
        "reading_basis": "read_against_axis",
        "control_value": 1.0,
        "treated_value": 1.8,
        "magnitude": 1.8,
        "magnitude_kind": "fold",
        "direction": "increase",
        "measurand": "transcript",
        "system": "C2C12 myotubes",
        "condition": "24 h",
        "rejection_reason": ""
    });
    json!({
        "id": "msg_fixture",
        "type": "message",
        "role": "assistant",
        "stop_reason": "end_turn",
        "content": [{ "type": "text", "text": reading.to_string() }]
    })
    .to_string()
}

/// One cache for retrieval and the model, seeded with the export, the image
/// and the model's reading of it.
async fn seeded(name: &str) -> (TempDir, Fetcher) {
    let dir = tempfile::Builder::new()
        .prefix(&format!("dr-l2-figure-{name}-"))
        .tempdir()
        .unwrap();
    let cache = Cache::new(dir.path());
    let pmid = Pmid::new(PMID).unwrap();
    cache
        .put(
            &CacheKey::today(
                DbSource::PubTator,
                pubtator::urls::export_biocjson(&[pmid], true),
            ),
            &export(),
        )
        .unwrap();
    let url = figures::pmc_figure_url("PMC1", FILE).unwrap();
    cache
        .put(
            &CacheKey::today(figures::image_source(), &url),
            &figures::cached_image_body(&url, IMAGE),
        )
        .unwrap();
    let fetcher = Fetcher::new(cache.clone()).unwrap();
    let image = figures::fetch_image(&fetcher, &url).await.unwrap();
    let request = FigureRequest {
        pmid: PMID,
        figure: "fig2",
        legend: LEGEND,
        chemical: "compoundx",
        gene: "GENE1",
        image: &image,
    };
    cache
        .put(&figures::reading_cache_key(&request), &reading_envelope())
        .unwrap();
    (dir, fetcher)
}

fn chem() -> ChemicalNames {
    ChemicalNames::new("MESH:D000001", ["compoundx".to_string()])
}

fn vocab() -> GeneVocabulary {
    GeneVocabulary::new(Some(7402), ["GENE1".to_string()])
}

async fn read(fetcher: &Fetcher, figures: &FigureRoute) -> dr_layer2::extract::PairReadings {
    let off = FreeCopyRoute::Off;
    let reader = dr_sources::reader::ReaderModel::scored_default();
    let trust = admitted(&reader);
    let route = ExtractionRoute::On {
        reader: &reader,
        trust: &trust,
        model: fetcher,
        api_key: None,
        max_statements_per_paper: 2,
        free_copies: &off,
        figures,
        tool: None,
        asking: None,
    };
    read_pair(
        fetcher,
        &route,
        &[dr_layer2::extract::PairPaper {
            pmid: Pmid::new(PMID).unwrap(),
            doi: None,
            pmcid: None,
            title: String::new(),
        }],
        "compoundx",
        &chem(),
        "GENE1",
        &vocab(),
    )
    .await
}

fn measured(proposed: usize, correct: usize, bar: f64) -> FigureTrust {
    FigureTrust::measured(
        FigureTrustScore {
            reader: figures::reader_fingerprint(),
            model: dr_sources::anthropic::MODEL.into(),
            gold_sha256: "ab".repeat(32),
            gold_rows: proposed,
            proposed,
            correct,
            scored_on: NaiveDate::from_ymd_opt(2026, 11, 14).unwrap(),
        },
        PrecisionBar::new(bar, 10).unwrap(),
    )
    .unwrap()
}

#[tokio::test]
async fn with_the_route_off_no_figure_is_read() {
    let (_dir, fetcher) = seeded("off").await;
    let r = read(&fetcher, &FigureRoute::Off).await;
    assert!(!r.figures.route_on);
    assert_eq!(r.figures.legends_about_pair, 0);
    assert!(r.figure_readings.is_empty());
}

#[tokio::test]
async fn an_unmeasured_reader_reports_its_reading_and_admits_none() {
    let (_dir, fetcher) = seeded("unmeasured").await;
    let route = FigureRoute::On(FigureReader::new(FigureTrust::Unmeasured));
    let r = read(&fetcher, &route).await;
    let t = &r.figures;
    assert!(t.route_on);
    assert!(t.trust.starts_with("unmeasured"), "{}", t.trust);
    assert_eq!(t.legends_about_pair, 1);
    assert_eq!(t.images_read, 1, "{:?}", t.images_unavailable);
    assert_eq!(t.attempted, 1);
    assert_eq!(t.verified, 1, "{:?}", t.refused_by_rule);
    assert_eq!(t.admitted, 0);
    assert_eq!(r.figure_readings.len(), 1);
    let v = &r.figure_readings[0];
    assert_eq!(v.locus.panel, "A");
    assert_eq!(v.locus.image_sha256, figures::sha256_hex(IMAGE));
    assert_eq!(fetcher.traffic().live_fetches, 0, "{}", fetcher.traffic());

    // And nothing reaches Slot 2: the unmeasured trust refuses the reading.
    assert!(FigureTrust::Unmeasured.admit(v.clone()).is_err());
}

#[tokio::test]
async fn a_measured_reader_above_the_bar_fills_slot_two_at_the_figure_tier() {
    let (_dir, fetcher) = seeded("measured").await;
    let trust = measured(20, 18, 0.8);
    let route = FigureRoute::On(FigureReader::new(trust.clone()));
    let r = read(&fetcher, &route).await;
    assert_eq!(r.figures.admitted, 1);
    let admitted = trust.admit(r.figure_readings[0].clone()).unwrap();
    let gene = dr_core::GeneRef::new(dr_core::Accession::ncbi_gene(7402).unwrap(), "GENE1");
    let eff = admitted
        .to_measured_effect("compoundx", gene, Direction::Up)
        .unwrap();
    assert_eq!(eff.provenance().tier(), EvidenceTier::FigureReading);
    assert!(eff.provenance().tier() < EvidenceTier::Primary);
    assert!((eff.fold_change() - 1.8).abs() < 1e-9);

    // Below the bar the same reading is reported and refused.
    let low = measured(20, 10, 0.8);
    assert!(!low.admits());
    assert!(low.admit(r.figure_readings[0].clone()).is_err());
}

/// A trust that clears the bar, so a test of what a reading does once
/// admitted is not also a test of the gate (`D-081`).
fn admitted(reader: &dr_sources::reader::ReaderModel) -> dr_layer2::extract::ReadingTrust {
    dr_layer2::extract::ReadingTrust::measured(
        dr_layer2::extract::ReadingTrustScore {
            reader: reader.clone(),
            fingerprint: dr_layer2::extract::reading_fingerprint(reader).1,
            gold_sha256: dr_layer2::extract::GOLD_SET_SHA256.into(),
            gold_rows: 40,
            attempted: 40,
            proposed: 11,
            agreed: 6,
            agreed_on_alternate: 3,
            false_positives: 0,
            wrong_measurand: 0,
            scored_on: "2026-11-06".parse().unwrap(),
            readings_from: None,
        },
        reader,
    )
    .unwrap()
}
