//! What a time-limit test prints when it fails: a 10 ms scheduling-stall
//! probe over the run, and the run's trace as a timeline. Printed for
//! every run; the test harness shows it only for a failing test.

use kgraf_orchestrator::{RunReport, TraceEvent};
use std::sync::Arc;
use std::time::Duration;

use super::support::now_ms;

/// Two 10 ms tickers during a run, one on an OS thread and one on the tokio
/// runtime, each keeping its longest gap and when it ended (ms after the run
/// was called). A long gap on both means the process was not scheduled; on
/// the runtime ticker only, something blocked the runtime's threads.
pub(crate) struct Stalls {
    stop: Arc<std::sync::atomic::AtomicBool>,
    os: std::thread::JoinHandle<(u64, i64)>,
    rt: tokio::task::JoinHandle<(u64, i64)>,
}

impl Stalls {
    pub(crate) fn start(called_ms: i64) -> Self {
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let tick = move |last: &mut i64, worst: &mut (u64, i64)| {
            let now = now_ms();
            let gap = u64::try_from(now - *last).unwrap_or(0);
            if gap > worst.0 {
                *worst = (gap, now - called_ms);
            }
            *last = now;
        };
        let os = {
            let stop = stop.clone();
            std::thread::spawn(move || {
                let (mut last, mut worst) = (now_ms(), (0, 0));
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(10));
                    tick(&mut last, &mut worst);
                }
                worst
            })
        };
        let rt = {
            let stop = stop.clone();
            tokio::spawn(async move {
                let (mut last, mut worst) = (now_ms(), (0, 0));
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                    tick(&mut last, &mut worst);
                }
                worst
            })
        };
        Self { stop, os, rt }
    }

    pub(crate) async fn report(self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let rt = self.rt.await.expect("runtime ticker");
        let os = self.os.join().expect("os ticker");
        eprintln!(
            "longest 10 ms tick gap: OS thread {} ms ending +{} ms; runtime {} ms ending +{} ms",
            os.0, os.1, rt.0, rt.1
        );
    }
}

/// The run's shape, printed with a failing test's output: when each trace
/// event happened, in ms after the run was called, with its duration, and
/// the run's status and notices. A timing failure is diagnosed from this.
pub(crate) fn timeline(called_ms: i64, took: Duration, report: &RunReport, trace: &[TraceEvent]) {
    eprintln!("run took {took:?}; status {:?}", report.status);
    for e in trace {
        let v = serde_json::to_value(e).expect("event");
        let at = v["at_ms"].as_i64().map_or(-1, |at| at - called_ms);
        let mut line = format!("  +{at} ms {}", v["event"].as_str().unwrap_or("?"));
        for key in [
            "action",
            "duration_ms",
            "elapsed_ms",
            "deadline_ms",
            "remaining_ms",
            "outcome",
            "passed",
            "state",
            "gate",
        ] {
            if let Some(x) = v.get(key).filter(|x| !x.is_null()) {
                line.push_str(&format!(" {key}={x}"));
            }
        }
        eprintln!("{line}");
    }
    eprintln!("  returned +{} ms", took.as_millis());
    for n in &report.notices {
        eprintln!("  notice: {n}");
    }
}
