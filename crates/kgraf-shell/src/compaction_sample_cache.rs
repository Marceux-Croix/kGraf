//! A per-file cache of the compaction samples read from run traces.
//!
//! A run's trace file only grows while the run lives and never changes after it.
//! The measurement re-reads every stored trace each interval, so a project with
//! many runs paid the full parse cost each time. An entry here is valid while the
//! file's length and modification time are the ones it was read at; a trace that
//! grew or was rewritten is read again, an unchanged one is not.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::compaction_measure::WorkerSample;

struct Entry {
    len: u64,
    modified: Option<SystemTime>,
    samples: Vec<WorkerSample>,
}

/// Samples by trace path, valid for the file state they were read at.
#[derive(Default)]
pub struct SampleCache {
    entries: HashMap<PathBuf, Entry>,
}

impl SampleCache {
    /// The samples of the trace at `path`: the cached ones when the file is
    /// unchanged, otherwise `load`'s result, which is then cached. A file whose
    /// metadata cannot be read is loaded and not cached. `load`'s error is
    /// returned and nothing is cached for it.
    pub fn samples_for(
        &mut self,
        path: &Path,
        load: impl FnOnce() -> Result<Vec<WorkerSample>, String>,
    ) -> Result<&[WorkerSample], String> {
        let stamp = std::fs::metadata(path)
            .ok()
            .map(|m| (m.len(), m.modified().ok()));
        if let Some((len, modified)) = stamp {
            let fresh = self
                .entries
                .get(path)
                .is_some_and(|e| e.len == len && e.modified == modified);
            if !fresh {
                let samples = load()?;
                self.entries.insert(
                    path.to_path_buf(),
                    Entry {
                        len,
                        modified,
                        samples,
                    },
                );
            }
            // The entry exists: it was fresh or has just been inserted.
            return Ok(self
                .entries
                .get(path)
                .map_or(&[][..], |e| e.samples.as_slice()));
        }
        self.entries.remove(path);
        let samples = load()?;
        Ok(self
            .entries
            .entry(path.to_path_buf())
            .or_insert(Entry {
                len: 0,
                modified: None,
                samples,
            })
            .samples
            .as_slice())
    }

    /// Forget every entry whose path is not in `live` (a removed run).
    pub fn retain_paths(&mut self, live: &HashSet<PathBuf>) {
        self.entries.retain(|p, _| live.contains(p));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn one() -> Vec<WorkerSample> {
        vec![WorkerSample {
            model: "m".into(),
            peak_tokens: 10,
            window_tokens: 100,
            held: true,
        }]
    }

    #[test]
    fn an_unchanged_file_is_not_read_again_and_a_grown_one_is() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("trace.jsonl");
        std::fs::write(&path, "a\n").expect("write");
        let loads = Cell::new(0);
        let load = || {
            loads.set(loads.get() + 1);
            Ok(one())
        };
        let mut cache = SampleCache::default();
        assert_eq!(cache.samples_for(&path, load).expect("first").len(), 1);
        assert_eq!(cache.samples_for(&path, load).expect("second").len(), 1);
        assert_eq!(loads.get(), 1, "an unchanged trace was parsed again");
        std::fs::write(&path, "a\nb\n").expect("grow");
        cache.samples_for(&path, load).expect("third");
        assert_eq!(loads.get(), 2, "a grown trace was served from the cache");
    }

    #[test]
    fn a_failed_read_is_not_cached_and_a_removed_run_is_forgotten() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("trace.jsonl");
        std::fs::write(&path, "a\n").expect("write");
        let mut cache = SampleCache::default();
        assert!(cache.samples_for(&path, || Err("bad".into())).is_err());
        let loads = Cell::new(0);
        cache
            .samples_for(&path, || {
                loads.set(loads.get() + 1);
                Ok(one())
            })
            .expect("retry");
        assert_eq!(loads.get(), 1, "the failure was cached");
        cache.retain_paths(&HashSet::new());
        assert!(cache.entries.is_empty());
    }
}
