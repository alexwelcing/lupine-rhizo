//! Pure-Rust CLI for `lupine-lab` — replaces per-study Python `verify.py`, stage-lock,
//! parent-split, bootstrap scoring, and Lean 4 receipt verification scripts.
#![forbid(unsafe_code)]

use anyhow::{anyhow, Context, Result};
use clap::{Parser, Subcommand};
use lupine_lab::{
    bootstrap::{evaluate_domain_campaign, ItemDecisionTruth, ResampleMode},
    manifest::{seal_stage_commitment, write_sha256_manifest},
    receipt::{verify_campaign_study_dir, verify_master_receipt_json},
    splits::assign_family_split,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "lupine-lab",
    about = "Pure-Rust scientific experiment verifier, bootstrap scorer, and Lean 4 receipt checker"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Verify a complete study directory (`SHA256SUMS`, chronological stage locks, leak guards, receipts, and optional Lean 4 proof + negative controls).
    VerifyDir {
        #[arg(long)]
        dir: PathBuf,
        #[arg(long)]
        lean: bool,
        #[arg(long)]
        lean_bin: Option<PathBuf>,
    },
    /// Verify a standalone experiment master receipt JSON (and optional Lean 4 proof + negative controls).
    VerifyReceipt {
        #[arg(long)]
        receipt: PathBuf,
        #[arg(long)]
        lean: bool,
        #[arg(long)]
        lean_bin: Option<PathBuf>,
    },
    /// Seal a chronological stage commitment (`checks/<stage>.sha256` and `checks/<stage>.utc`).
    SealStage {
        #[arg(long)]
        dir: PathBuf,
        #[arg(long)]
        stage: String,
        #[arg(long)]
        utc: String,
        #[arg(required = true)]
        files: Vec<String>,
    },
    /// Seal `SHA256SUMS` over every non-ignored regular file in a study directory.
    SealInventory {
        #[arg(long)]
        dir: PathBuf,
    },
    /// Deterministically assign a parent material / chemical system to `development` or `held_out`.
    SplitFamily {
        #[arg(long)]
        salt: String,
        #[arg(long)]
        domain: String,
        #[arg(long)]
        family: String,
    },
    /// Score multi-domain frozen decisions with `10,000`-draw cluster-stratified bootstrap and emit `dev.lupine.experiment-receipt/v1`.
    Score {
        #[arg(long)]
        input: PathBuf,
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        lean: bool,
        #[arg(long)]
        lean_bin: Option<PathBuf>,
    },
}

#[derive(Deserialize)]
struct ScoreDomainInput {
    budget_cap: usize,
    #[serde(default = "default_resample")]
    resample_mode: ResampleMode,
    #[serde(default = "default_draws")]
    bootstrap_draws: usize,
    #[serde(default = "default_seed")]
    seed: u64,
    items: Vec<ItemDecisionTruth>,
}

fn default_resample() -> ResampleMode {
    ResampleMode::WholeFamilyCluster
}
fn default_draws() -> usize {
    10_000
}
fn default_seed() -> u64 {
    20_261_215
}

#[derive(Deserialize)]
struct ScoreBatchInput {
    generated_utc: String,
    domains: BTreeMap<String, ScoreDomainInput>,
}

#[derive(Serialize)]
struct EmittedReceipt {
    schema: &'static str,
    generated_utc: String,
    domains: BTreeMap<String, lupine_lab::bootstrap::DomainCampaignEvaluation>,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Commands::VerifyDir {
            dir,
            lean,
            lean_bin,
        } => {
            let res = verify_campaign_study_dir(&dir, lean, lean_bin.as_deref())
                .map_err(|e| anyhow!("{e}"))?;
            let out = json!({
                "ok": true,
                "files_verified": res.files_verified,
                "stages_verified": res.stages.iter().map(|s| json!({
                    "stage": s.name,
                    "timestamp_utc": s.timestamp_utc,
                    "committed_files": s.committed_files,
                    "manifest_sha256": s.manifest_sha256,
                })).collect::<Vec<_>>(),
                "domain_family_counts": res.domain_family_counts,
                "receipt_schema": res.master_receipt.schema,
                "colab_teardown_verified": res.master_receipt.colab_teardown_verified,
                "domains": res.master_receipt.ledgers.iter().map(|l| json!({
                    "domain": l.domain,
                    "admissible": l.admissible_cases,
                    "abstained": l.abstained_cases,
                    "purchased": l.purchased_cases,
                    "budget_cap": l.budget_cap,
                    "missed_disagreements": l.missed_disagreements,
                    "harmful_interventions": l.harmful_interventions,
                    "promoted": l.promoted,
                })).collect::<Vec<_>>(),
                "lean_verified": res.master_receipt.lean_certificate.is_some(),
                "lean_negative_controls_rejected": res.master_receipt.lean_certificate.as_ref().map(|c| c.negative_controls_rejected).unwrap_or(0),
            });
            println!("{}", serde_json::to_string_pretty(&out)?);
        }
        Commands::VerifyReceipt {
            receipt,
            lean,
            lean_bin,
        } => {
            let bytes = fs::read(&receipt)
                .with_context(|| format!("failed reading {}", receipt.display()))?;
            let res = verify_master_receipt_json(&bytes, lean, lean_bin.as_deref())
                .map_err(|e| anyhow!("{e}"))?;
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
        Commands::SealStage {
            dir,
            stage,
            utc,
            files,
        } => {
            let st =
                seal_stage_commitment(&dir, &stage, &utc, &files).map_err(|e| anyhow!("{e}"))?;
            println!(
                "Sealed stage '{}' ({} files) at {} -> {}",
                st.name, st.committed_files, st.timestamp_utc, st.manifest_sha256
            );
        }
        Commands::SealInventory { dir } => {
            let entries = write_sha256_manifest(&dir).map_err(|e| anyhow!("{e}"))?;
            println!(
                "Wrote SHA256SUMS ({} files) in {}",
                entries.len(),
                dir.display()
            );
        }
        Commands::SplitFamily {
            salt,
            domain,
            family,
        } => {
            let role = assign_family_split(&salt, &domain, &family);
            println!("{}", role.as_str());
        }
        Commands::Score {
            input,
            out,
            lean,
            lean_bin,
        } => {
            let bytes =
                fs::read(&input).with_context(|| format!("failed reading {}", input.display()))?;
            let batch: ScoreBatchInput = serde_json::from_slice(&bytes)?;
            let mut domains_out = BTreeMap::new();
            for (dom, spec) in batch.domains {
                let ev = evaluate_domain_campaign(
                    &dom,
                    spec.budget_cap,
                    &spec.items,
                    spec.resample_mode,
                    spec.bootstrap_draws,
                    spec.seed,
                )
                .map_err(|e| anyhow!("{e}"))?;
                domains_out.insert(dom, ev);
            }
            let receipt = EmittedReceipt {
                schema: "dev.lupine.experiment-receipt/v1",
                generated_utc: batch.generated_utc,
                domains: domains_out,
            };
            let out_bytes = serde_json::to_vec_pretty(&receipt)?;
            verify_master_receipt_json(&out_bytes, lean, lean_bin.as_deref())
                .map_err(|e| anyhow!("{e}"))?;
            fs::write(&out, out_bytes)?;
            println!("Scored and verified receipt -> {}", out.display());
        }
    }
    Ok(())
}
