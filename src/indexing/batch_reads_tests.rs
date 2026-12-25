use std::sync::atomic::{AtomicBool, Ordering};

use super::BatchReads;

/// The files of `parsed` that `reads` still lets a batch publish.
fn publishable(
    reads: &BatchReads,
    mut parsed: Vec<(super::ReadAt, &'static str)>,
) -> Vec<&'static str> {
    reads
        .publish()
        .retain_current(&mut parsed, |uri: &&'static str| uri);
    parsed.into_iter().map(|(_, uri)| uri).collect()
}

#[test]
fn only_what_was_read_before_a_change_is_dropped() {
    let reads = BatchReads::default();
    let _batch = reads.begin();
    let before = reads.now();
    reads.supersede(["file:///a.php"]);
    let after = reads.now();

    assert_eq!(
        publishable(
            &reads,
            vec![(before, "file:///a.php"), (before, "file:///b.php")]
        ),
        ["file:///b.php"]
    );
    assert_eq!(
        publishable(&reads, vec![(after, "file:///a.php")]),
        ["file:///a.php"]
    );
}

#[test]
fn changes_are_remembered_until_the_last_batch_ends() {
    let reads = BatchReads::default();
    let remembered = || reads.state.lock().superseded.len();

    reads.supersede(["file:///a.php"]);
    assert_eq!(remembered(), 0, "no batch holds anything");

    let first = reads.begin();
    let second = reads.begin();
    reads.supersede(["file:///a.php"]);
    drop(first);
    assert_eq!(remembered(), 1);
    drop(second);
    assert_eq!(remembered(), 0);
}

/// A batch that is publishing has already decided what to publish, so the
/// purge that follows has to come after it.
#[test]
fn a_change_waits_for_a_batch_that_is_publishing() {
    let reads = BatchReads::default();
    let _batch = reads.begin();
    let published = AtomicBool::new(false);
    let publishing = reads.publish();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            reads.supersede(["file:///a.php"]);
            assert!(published.load(Ordering::SeqCst));
        });
        // Long enough for a change that does not wait to get past.
        std::thread::sleep(std::time::Duration::from_millis(50));
        // A batch published from within the publication is let through.
        drop(reads.publish());
        published.store(true, Ordering::SeqCst);
        drop(publishing);
    });
}
