//! The batch-parsing engine behind the workspace index.
//!
//! Parses a batch of files into owned index updates on parallel workers
//! and publishes them, reporting weighted progress as it goes.
//!
//! The parallel passes run on [`crate::parallel::map_indexed`], whose
//! workers carry [`PARSE_WORKER_STACK_SIZE`](crate::PARSE_WORKER_STACK_SIZE)
//! stacks; see the "Performance Anti-Patterns" note in the contributor
//! guide.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use super::batch_reads::ReadAt;
use super::preload::index_progress_weight_for_path;
use crate::Backend;
use crate::parser::AstIndexParseResult;

impl Backend {
    /// Parse a batch of files, each paired with its progress weight, on
    /// parallel workers, reading each one through [`Self::get_file_content`].
    ///
    /// Workers parse files into owned index updates, then a single merge
    /// publishes the whole batch (see [`Self::parse_batch_parallel`]).
    pub(crate) fn parse_weighed_uris_parallel_with_progress(
        &self,
        files: &[(String, u64)],
        progress: Option<&(dyn Fn(usize, usize, u64, u64) + Sync)>,
    ) {
        self.parse_batch_parallel(
            files,
            |(uri, _)| uri.as_str(),
            |(_, weight)| *weight,
            |(uri, _)| self.get_file_content(uri),
            progress,
            true,
        );
    }

    /// [`Self::parse_paths_parallel_with_progress`] for files paired with
    /// their progress weight.
    pub(crate) fn parse_weighed_paths_parallel_with_progress(
        &self,
        files: &[((String, PathBuf), u64)],
        progress: Option<&(dyn Fn(usize, usize, u64, u64) + Sync)>,
    ) {
        self.parse_batch_parallel(
            files,
            |((uri, _), _)| uri.as_str(),
            |(_, weight)| *weight,
            |((_, path), _)| crate::util::read_php_source(path),
            progress,
            true,
        );
    }

    /// Parse a batch of files from disk paths in parallel.
    ///
    /// Each entry is `(uri, path)`.  The file is read from disk and parsed in
    /// a worker thread.  Work is pulled from a shared atomic counter so large
    /// files cannot leave one fixed chunk as the long tail.
    pub(crate) fn parse_paths_parallel_with_progress(
        &self,
        files: &[(String, PathBuf)],
        progress: Option<&(dyn Fn(usize, usize, u64, u64) + Sync)>,
    ) {
        self.parse_batch_parallel(
            files,
            |(uri, _)| uri.as_str(),
            |(_, path)| index_progress_weight_for_path(path),
            |(_, path)| crate::util::read_php_source(path),
            progress,
            true,
        );
    }

    /// [`Self::parse_paths_parallel_with_progress`] for files a search is
    /// about to read, which keeps every one of them resident.
    pub(crate) fn parse_paths_parallel_awake(&self, files: &[(String, PathBuf)]) {
        self.parse_batch_parallel(
            files,
            |(uri, _)| uri.as_str(),
            |(_, path)| index_progress_weight_for_path(path),
            |(_, path)| crate::util::read_php_source(path),
            None,
            false,
        );
    }

    /// Parse a batch of items into owned index updates on parallel
    /// workers, then publish them.
    ///
    /// The caller supplies how to read an item's URI, its progress weight,
    /// and its content.  Everything else (work ordering, thread sizing,
    /// progress accounting, and the merge) is shared by every batch
    /// parser.  Workers claim indices from a shared cursor in
    /// largest-first order so one oversized file cannot become the long
    /// tail of the batch.
    ///
    /// The batch is published in a single merge, except for dormancy
    /// candidates when `let_sleep` is set: those are published
    /// [`DORMANT_CHUNK`] at a time and put to sleep (see
    /// [`Self::put_to_sleep`]) after each, so their parses never all sit
    /// in memory at once.
    ///
    /// A merge runs on one thread, so the next chunk is parsed while the
    /// previous one merges rather than leaving the workers idle.  At most
    /// two chunks of parses are alive at a time: the one merging and the
    /// one being parsed.
    ///
    /// A file that changes on disk after a worker read it is left out of
    /// the merge (see [`BatchReads`](super::batch_reads::BatchReads)):
    /// whoever reports the change indexes the file again.
    fn parse_batch_parallel<T: Sync>(
        &self,
        items: &[T],
        uri_of: impl Fn(&T) -> &str + Sync,
        weight_of: impl Fn(&T) -> u64 + Sync,
        content_of: impl Fn(&T) -> Option<String> + Sync,
        progress: Option<&(dyn Fn(usize, usize, u64, u64) + Sync)>,
        let_sleep: bool,
    ) {
        if items.is_empty() {
            return;
        }
        let _batch = self.batch_reads.begin();
        let weights: Vec<u64> = items.iter().map(&weight_of).collect();
        let counter = ParseCounter {
            parsed: AtomicUsize::new(0),
            parsed_units: AtomicU64::new(0),
            total: items.len(),
            total_units: weights.iter().copied().sum::<u64>().max(1),
        };
        let candidates = let_sleep.then(|| self.dormancy_candidates());
        let (dormant, resident): (Vec<usize>, Vec<usize>) = (0..items.len()).partition(|&idx| {
            candidates
                .as_ref()
                .is_some_and(|eligible| eligible(uri_of(&items[idx])))
        });

        // Each chunk paired with whether it is put to sleep once published.
        let chunks: Vec<(&[usize], bool)> = std::iter::once((resident.as_slice(), false))
            .chain(dormant.chunks(DORMANT_CHUNK).map(|chunk| (chunk, true)))
            .filter(|(chunk, _)| !chunk.is_empty())
            .collect();

        let parse = |batch: &[usize]| {
            self.parse_chunk(batch, &weights, &counter, progress, |idx| {
                let item = &items[idx];
                let read_at = self.batch_reads.now();
                let content = content_of(item)?;
                let result = self.parse_ast_index_update_for_index(uri_of(item), &content);
                Some((read_at, result))
            })
        };
        let Some(&(first, _)) = chunks.first() else {
            return;
        };
        let mut parsed = parse(first);
        for (position, &(chunk, sleeps)) in chunks.iter().enumerate() {
            let next = chunks.get(position + 1).map(|&(next, _)| next);
            let is_last = next.is_none();
            parsed = std::thread::scope(|scope| {
                let ahead = next.and_then(|next| {
                    std::thread::Builder::new()
                        .name("workspace-parse-ahead".into())
                        .stack_size(crate::PARSE_WORKER_STACK_SIZE)
                        .spawn_scoped(scope, move || parse(next))
                        .inspect_err(|error| {
                            tracing::error!("failed to spawn workspace-parse-ahead thread: {error}")
                        })
                        .ok()
                });
                self.publish_parsed(std::mem::take(&mut parsed), is_last, &counter, progress);
                if sleeps {
                    self.put_to_sleep(chunk.iter().map(|&idx| uri_of(&items[idx])));
                }
                match ahead {
                    Some(handle) => handle
                        .join()
                        .unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
                    None => next.map(parse).unwrap_or_default(),
                }
            });
        }
    }

    /// Parse the items at `batch` (indices into `weights`) on parallel
    /// workers, returning their results in index order.
    fn parse_chunk(
        &self,
        batch: &[usize],
        weights: &[u64],
        counter: &ParseCounter,
        progress: Option<&(dyn Fn(usize, usize, u64, u64) + Sync)>,
        parse_item: impl Fn(usize) -> Option<(ReadAt, AstIndexParseResult)> + Sync,
    ) -> Vec<(ReadAt, AstIndexParseResult)> {
        let report = |idx: usize| {
            report_weighted_parse_progress(
                progress,
                &counter.parsed,
                &counter.parsed_units,
                weights[idx],
                counter.total,
                counter.total_units,
            );
        };

        // For very small batches, avoid thread overhead.
        if batch.len() <= 2 {
            let mut results = Vec::with_capacity(batch.len());
            for &idx in batch {
                results.extend(parse_item(idx));
                report(idx);
            }
            return results;
        }

        // Workers claim positions in the largest-first order, so the index
        // the pool reports is a position in that order, not the item's own.
        let batch_weights: Vec<u64> = batch.iter().map(|&idx| weights[idx]).collect();
        let work_order = largest_first_work_order(&batch_weights);
        let mut results =
            crate::parallel::map_indexed("workspace-parse", batch.len(), |_, work_idx| {
                let idx = batch[work_order[work_idx]];
                let result = parse_item(idx).map(|result| (idx, result));
                report(idx);
                result
            });
        results.sort_by_key(|(_, (idx, _))| *idx);
        results.into_iter().map(|(_, (_, result))| result).collect()
    }

    /// Publish one merge of [`Self::parse_batch_parallel`], reporting the
    /// batch complete first when it is the last one.
    fn publish_parsed(
        &self,
        mut results: Vec<(ReadAt, AstIndexParseResult)>,
        is_last: bool,
        counter: &ParseCounter,
        progress: Option<&(dyn Fn(usize, usize, u64, u64) + Sync)>,
    ) {
        if is_last {
            report_weighted_merge_progress(progress, counter.total, counter.total_units);
        }
        let publishing = self.batch_reads.publish();
        publishing.retain_current(&mut results, AstIndexParseResult::uri);
        self.apply_ast_index_parse_results_batch(
            results.into_iter().map(|(_, result)| result).collect(),
        );
    }
}

fn report_weighted_parse_progress(
    progress: Option<&(dyn Fn(usize, usize, u64, u64) + Sync)>,
    parsed: &AtomicUsize,
    parsed_units: &AtomicU64,
    weight: u64,
    total: usize,
    total_units: u64,
) {
    let done = parsed.fetch_add(1, Ordering::Relaxed) + 1;
    let done_units = parsed_units.fetch_add(weight, Ordering::Relaxed) + weight;
    let file_report_every = (total / 100).max(1);
    let unit_report_every = (total_units / 100).max(1);
    let crossed_unit_boundary =
        done_units == total_units || done_units % unit_report_every < weight.min(unit_report_every);

    if done == 1 || done == total || done.is_multiple_of(file_report_every) || crossed_unit_boundary
    {
        report_weighted_progress(progress, done, total, done_units, total_units);
    }
}

fn report_weighted_merge_progress(
    progress: Option<&(dyn Fn(usize, usize, u64, u64) + Sync)>,
    total: usize,
    total_units: u64,
) {
    report_weighted_progress(progress, total, total, total_units, total_units);
}

fn report_weighted_progress(
    progress: Option<&(dyn Fn(usize, usize, u64, u64) + Sync)>,
    done: usize,
    total: usize,
    done_units: u64,
    total_units: u64,
) {
    if let Some(progress) = progress {
        progress(done, total, done_units, total_units);
    }
}

/// How many files of installed packages one merge publishes before they
/// are put to sleep, which bounds how many of their parses are in memory
/// at once.
const DORMANT_CHUNK: usize = 1024;

/// Progress shared by every merge of one [`Backend::parse_batch_parallel`]
/// call.
struct ParseCounter {
    parsed: AtomicUsize,
    parsed_units: AtomicU64,
    total: usize,
    total_units: u64,
}

pub(crate) fn largest_first_work_order(weights: &[u64]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..weights.len()).collect();
    order.sort_by_key(|&idx| std::cmp::Reverse(weights[idx]));
    order
}

#[cfg(test)]
#[path = "parse_batch_tests.rs"]
mod tests;
