//! Local benchmarking.
//!
//! VYTRON measures *its own* small, deterministic workloads and reports the
//! resulting throughput. It does not report FPS, and it does not compare against
//! a fabricated database of other machines: results are meaningful only as a
//! before/after comparison on the same hardware.
//!
//! Workload sizes are chosen so a full run takes a few seconds even on a 2000s
//! era single-core machine.

#![forbid(unsafe_code)]

use std::hint::black_box;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use vytron_common::{Result, VytronError};
use vytron_database::Database;

/// Kinds of measurement VYTRON can actually perform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BenchKind {
    IntegerMath,
    FloatingPoint,
    MemoryBandwidth,
    MultiCoreScaling,
}

impl BenchKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::IntegerMath => "Integer math (single thread)",
            Self::FloatingPoint => "Floating point (single thread)",
            Self::MemoryBandwidth => "Memory bandwidth",
            Self::MultiCoreScaling => "Multi-core integer throughput",
        }
    }

    pub fn unit(self) -> &'static str {
        match self {
            Self::IntegerMath | Self::FloatingPoint | Self::MultiCoreScaling => "Mops/s",
            Self::MemoryBandwidth => "GB/s",
        }
    }

    pub fn all() -> [BenchKind; 4] {
        [
            Self::IntegerMath,
            Self::FloatingPoint,
            Self::MemoryBandwidth,
            Self::MultiCoreScaling,
        ]
    }

    pub fn from_key(text: &str) -> Option<Self> {
        match text {
            "integer" => Some(Self::IntegerMath),
            "float" => Some(Self::FloatingPoint),
            "memory" => Some(Self::MemoryBandwidth),
            "multicore" => Some(Self::MultiCoreScaling),
            _ => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::IntegerMath => "integer",
            Self::FloatingPoint => "float",
            Self::MemoryBandwidth => "memory",
            Self::MultiCoreScaling => "multicore",
        }
    }
}

/// One measured result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    pub kind: BenchKind,
    /// Throughput in `unit()`, or `0.0` when the measurement is unsupported.
    pub score: f64,
    pub unit: String,
    pub duration_ms: u64,
    pub threads: usize,
    /// Set when the workload could not run on this machine.
    pub unsupported: Option<String>,
}

/// A complete benchmark run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BenchmarkRun {
    pub started_at: i64,
    pub duration_ms: u64,
    pub fingerprint: String,
    pub samples: Vec<Sample>,
    pub notes: Vec<String>,
}

impl BenchmarkRun {
    pub fn sample(&self, kind: BenchKind) -> Option<&Sample> {
        self.samples.iter().find(|s| s.kind == kind)
    }
}

/// Change between two runs of the same workload.
#[derive(Debug, Clone, PartialEq)]
pub struct Comparison {
    pub kind: BenchKind,
    pub previous: f64,
    pub current: f64,
    /// Percentage change; positive means faster.
    pub change_percent: f64,
}

fn xorshift_workload(iterations: u64) -> u64 {
    let mut state: u64 = 0x2545_F491_4F6C_DD1D;
    let mut acc = 0u64;
    for _ in 0..iterations {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        acc = acc.wrapping_add(state);
    }
    black_box(acc)
}

fn float_workload(iterations: u64) -> f64 {
    let mut value = 1.0f64;
    for i in 0..iterations {
        let x = (i as f64).mul_add(0.000_001, 1.0);
        value = (value * x).sqrt();
        if value > 1e6 {
            value = 1.0;
        }
    }
    black_box(value)
}

fn integer_bench() -> Sample {
    let iterations = 12_000_000u64;
    let start = Instant::now();
    let _ = xorshift_workload(iterations);
    let elapsed = start.elapsed();
    let seconds = elapsed.as_secs_f64().max(1e-9);
    Sample {
        kind: BenchKind::IntegerMath,
        score: iterations as f64 / seconds / 1_000_000.0,
        unit: BenchKind::IntegerMath.unit().to_string(),
        duration_ms: elapsed.as_millis() as u64,
        threads: 1,
        unsupported: None,
    }
}

fn float_bench() -> Sample {
    let iterations = 4_000_000u64;
    let start = Instant::now();
    let _ = float_workload(iterations);
    let elapsed = start.elapsed();
    let seconds = elapsed.as_secs_f64().max(1e-9);
    Sample {
        kind: BenchKind::FloatingPoint,
        score: iterations as f64 / seconds / 1_000_000.0,
        unit: BenchKind::FloatingPoint.unit().to_string(),
        duration_ms: elapsed.as_millis() as u64,
        threads: 1,
        unsupported: None,
    }
}

/// Sequential write-then-read over a 32 MiB buffer.
fn memory_bench() -> Sample {
    const SIZE: usize = 32 * 1024 * 1024;
    let mut buffer = vec![0u8; SIZE];
    let start = Instant::now();
    for (index, slot) in buffer.iter_mut().enumerate() {
        *slot = (index as u8).wrapping_mul(31);
    }
    let mut sum: u64 = 0;
    for chunk in buffer.chunks(8) {
        let mut word = [0u8; 8];
        word.copy_from_slice(chunk);
        sum = sum.wrapping_add(u64::from_le_bytes(word));
    }
    let elapsed = start.elapsed();
    black_box(sum);
    let seconds = elapsed.as_secs_f64().max(1e-9);
    // Both the write pass and the read pass moved SIZE bytes.
    let gigabytes = (SIZE as f64 * 2.0) / 1_000_000_000.0;
    Sample {
        kind: BenchKind::MemoryBandwidth,
        score: gigabytes / seconds,
        unit: BenchKind::MemoryBandwidth.unit().to_string(),
        duration_ms: elapsed.as_millis() as u64,
        threads: 1,
        unsupported: None,
    }
}

fn multicore_bench() -> Sample {
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    if threads < 2 {
        return Sample {
            kind: BenchKind::MultiCoreScaling,
            score: 0.0,
            unit: BenchKind::MultiCoreScaling.unit().to_string(),
            duration_ms: 0,
            threads,
            unsupported: Some(
                "This machine reports a single logical processor, so multi-core scaling cannot \
                 be measured."
                    .to_string(),
            ),
        };
    }
    let per_thread = 4_000_000u64;
    let start = Instant::now();
    let handles: Vec<_> = (0..threads)
        .map(|_| std::thread::spawn(move || xorshift_workload(per_thread)))
        .collect();
    for handle in handles {
        let _ = handle.join();
    }
    let elapsed = start.elapsed();
    let seconds = elapsed.as_secs_f64().max(1e-9);
    let total = per_thread as f64 * threads as f64;
    Sample {
        kind: BenchKind::MultiCoreScaling,
        score: total / seconds / 1_000_000.0,
        unit: BenchKind::MultiCoreScaling.unit().to_string(),
        duration_ms: elapsed.as_millis() as u64,
        threads,
        unsupported: None,
    }
}

/// Run every workload and return the measured results.
pub fn run_all(fingerprint: &str) -> BenchmarkRun {
    let start = Instant::now();
    let started_at = vytron_common::time::unix_now();
    let samples = vec![
        integer_bench(),
        float_bench(),
        memory_bench(),
        multicore_bench(),
    ];
    BenchmarkRun {
        started_at,
        duration_ms: start.elapsed().as_millis() as u64,
        fingerprint: fingerprint.to_string(),
        samples,
        notes: vec![
            "Scores measure VYTRON's own workloads on this machine. They are comparable only \
             with other runs on the same hardware."
                .to_string(),
            "No FPS or graphics measurements are produced by this benchmark.".to_string(),
        ],
    }
}

/// Compare two runs of the same workload.
pub fn compare(current: &BenchmarkRun, previous: &BenchmarkRun) -> Vec<Comparison> {
    let mut out = Vec::new();
    for sample in &current.samples {
        if let Some(old) = previous.sample(sample.kind) {
            if old.score <= 0.0 || sample.unsupported.is_some() || old.unsupported.is_some() {
                continue;
            }
            out.push(Comparison {
                kind: sample.kind,
                previous: old.score,
                current: sample.score,
                change_percent: (sample.score - old.score) / old.score * 100.0,
            });
        }
    }
    out
}

/// Persist a run in the local database.
pub fn store(db: &Database, run: &BenchmarkRun) -> Result<i64> {
    let payload = serde_json::to_string(run)
        .map_err(|e| VytronError::Internal(format!("serialising benchmark: {e}")))?;
    db.insert_benchmark(&run.fingerprint, &payload)
}

/// Load the most recent run for this machine.
pub fn latest_for(db: &Database, fingerprint: &str) -> Result<Option<BenchmarkRun>> {
    let Some(stored) = db.latest_benchmark(fingerprint)? else {
        return Ok(None);
    };
    let run = serde_json::from_str(&stored.payload)
        .map_err(|e| VytronError::Parse(format!("stored benchmark is corrupt: {e}")))?;
    Ok(Some(run))
}

/// Load recent runs, newest first.
pub fn history(db: &Database, limit: usize) -> Result<Vec<(i64, BenchmarkRun)>> {
    let mut out = Vec::new();
    for stored in db.list_benchmarks(limit)? {
        match serde_json::from_str::<BenchmarkRun>(&stored.payload) {
            Ok(run) => out.push((stored.id, run)),
            Err(_) => continue, // Skip unreadable rows instead of failing the page.
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workloads_produce_positive_scores() {
        let run = run_all("test-fingerprint");
        assert_eq!(run.samples.len(), 4);
        for sample in &run.samples {
            if sample.unsupported.is_none() {
                assert!(
                    sample.score > 0.0,
                    "{:?} scored {}",
                    sample.kind,
                    sample.score
                );
            }
        }
        assert_eq!(run.fingerprint, "test-fingerprint");
    }

    #[test]
    fn comparison_needs_matching_kinds() {
        let first = run_all("a");
        let mut second = run_all("a");
        // Halve one score to force a measurable difference.
        if let Some(sample) = second
            .samples
            .iter_mut()
            .find(|s| s.kind == BenchKind::IntegerMath)
        {
            sample.score /= 2.0;
        }
        let comparisons = compare(&second, &first);
        let integer = comparisons
            .iter()
            .find(|c| c.kind == BenchKind::IntegerMath)
            .expect("integer comparison");
        assert!(integer.change_percent < 0.0);
    }

    #[test]
    fn runs_roundtrip_through_the_database() {
        let db = Database::open_in_memory().unwrap();
        let run = run_all("fp-1");
        let id = store(&db, &run).unwrap();
        assert!(id > 0);
        let loaded = latest_for(&db, "fp-1").unwrap().expect("stored run");
        assert_eq!(loaded.samples.len(), run.samples.len());
        assert_eq!(loaded.fingerprint, "fp-1");
        assert!(latest_for(&db, "other-machine").unwrap().is_none());
        let history = history(&db, 5).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].0, id);
    }

    #[test]
    fn kind_keys_roundtrip() {
        for kind in BenchKind::all() {
            assert_eq!(BenchKind::from_key(kind.key()), Some(kind));
        }
        assert_eq!(BenchKind::from_key("fps"), None);
    }

    #[test]
    fn multicore_is_honest_on_single_core_machines() {
        // On a 1-core machine the workload must return `unsupported`, not a
        // fabricated score.
        let sample = multicore_bench();
        if sample.threads < 2 {
            assert!(sample.unsupported.is_some());
            assert_eq!(sample.score, 0.0);
        } else {
            assert!(sample.score > 0.0);
        }
    }
}
