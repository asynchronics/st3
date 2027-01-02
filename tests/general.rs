use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread::spawn;

use st3::{fifo, lifo, StealError};

// Note: test values are boxed in Miri tests so that destructors called on freed
// values and forgotten destructors can be detected.

#[cfg(miri)]
type TestValue<T> = Box<T>;

#[cfg(not(miri))]
#[derive(Debug, Default, PartialEq)]
struct TestValue<T>(T);

#[cfg(not(miri))]
impl<T> TestValue<T> {
    fn new(val: T) -> Self {
        Self(val)
    }
}

#[cfg(not(miri))]
impl<T> std::ops::Deref for TestValue<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0
    }
}

// Rotates the internal ring buffer indices by `n` (FIFO queue).
fn fifo_rotate<T: Default + std::fmt::Debug>(worker: &fifo::Worker<T>, n: usize) {
    let stealer = worker.stealer();
    let dummy_worker = fifo::Worker::<T>::new(2);

    for _ in 0..n {
        worker.push(T::default()).unwrap();
        stealer.steal_and_pop(&dummy_worker, |_| 1).unwrap();
    }
}

// Rotates the internal ring buffer indices by `n` (LIFO queue).
fn lifo_rotate<T: Default + std::fmt::Debug>(worker: &lifo::Worker<T>, n: usize) {
    let stealer = worker.stealer();
    let dummy_worker = lifo::Worker::<T>::new(2);

    for _ in 0..n {
        worker.push(T::default()).unwrap();
        stealer.steal_and_pop(&dummy_worker, |_| 1).unwrap();
    }
}

macro_rules! stealer_equality {
    ($flavor:ident, $test_name:ident) => {
        #[test]
        fn $test_name() {
            let worker_a = $flavor::Worker::<TestValue<u32>>::new(32);
            let worker_b = $flavor::Worker::<TestValue<u32>>::new(32);

            assert_eq!(worker_a.stealer(), worker_a.stealer());
            assert_ne!(worker_b.stealer(), worker_a.stealer());
            assert_eq!(worker_b.stealer(), worker_b.stealer());
            assert_ne!(worker_a.stealer(), worker_b.stealer());
        }
    };
}

stealer_equality!(fifo, fifo_stealer_equality);
stealer_equality!(lifo, lifo_stealer_equality);

macro_rules! stealer_ref_equality {
    ($flavor:ident, $test_name:ident) => {
        #[test]
        fn $test_name() {
            let worker_a = $flavor::Worker::<TestValue<u32>>::new(32);
            let worker_b = $flavor::Worker::<TestValue<u32>>::new(32);

            assert_eq!(worker_a.stealer_ref(), &worker_a.stealer());
            assert_ne!(worker_b.stealer_ref(), &worker_a.stealer());
            assert_eq!(worker_b.stealer_ref(), &worker_b.stealer());
            assert_ne!(worker_a.stealer_ref(), &worker_b.stealer());
        }
    };
}

stealer_ref_equality!(fifo, fifo_ref_stealer_equality);
stealer_ref_equality!(lifo, lifo_ref_stealer_equality);

#[test]
fn fifo_single_threaded_steal() {
    const ROTATIONS: &[usize] = if cfg!(miri) {
        &[42]
    } else {
        &[0, 255, 256, 257, 65535, 65536, 65537]
    };

    for &rotation in ROTATIONS {
        let worker1 = fifo::Worker::new(128);
        let worker2 = fifo::Worker::new(128);
        let stealer1 = worker1.stealer();
        fifo_rotate(&worker1, rotation);
        fifo_rotate(&worker2, rotation);

        worker1.push(TestValue::new(1)).unwrap();
        worker1.push(TestValue::new(2)).unwrap();
        worker1.push(TestValue::new(3)).unwrap();
        worker1.push(TestValue::new(4)).unwrap();

        assert_eq!(worker1.pop().map(|e| *e), Some(1));
        assert_eq!(
            stealer1
                .steal_and_pop(&worker2, |_| 2)
                .map(|(e, s)| (*e, s)),
            Ok((3, 1))
        );
        assert_eq!(worker1.pop().map(|e| *e), Some(4));
        assert_eq!(worker1.pop(), None);
        assert_eq!(worker2.pop().map(|e| *e), Some(2));
        assert_eq!(worker2.pop(), None);
    }
}

#[test]
fn lifo_single_threaded_steal() {
    const ROTATIONS: &[usize] = if cfg!(miri) {
        &[42]
    } else {
        &[0, 255, 256, 257, 65535, 65536, 65537]
    };

    for &rotation in ROTATIONS {
        let worker1 = lifo::Worker::new(128);
        let worker2 = lifo::Worker::new(128);
        let stealer1 = worker1.stealer();
        lifo_rotate(&worker1, rotation);
        lifo_rotate(&worker2, rotation);

        worker1.push(TestValue::new(1)).unwrap();
        worker1.push(TestValue::new(2)).unwrap();
        worker1.push(TestValue::new(3)).unwrap();
        worker1.push(TestValue::new(4)).unwrap();

        assert_eq!(worker1.pop().map(|e| *e), Some(4));
        assert_eq!(
            stealer1
                .steal_and_pop(&worker2, |_| 2)
                .map(|(e, s)| (*e, s)),
            Ok((2, 1))
        );
        assert_eq!(worker1.pop().map(|e| *e), Some(3));
        assert_eq!(worker1.pop(), None);
        assert_eq!(worker2.pop().map(|e| *e), Some(1));
        assert_eq!(worker2.pop(), None);
    }
}

#[test]
fn fifo_self_steal() {
    const ROTATIONS: &[usize] = if cfg!(miri) {
        &[42]
    } else {
        &[0, 255, 256, 257, 65535, 65536, 65537]
    };

    for &rotation in ROTATIONS {
        let worker = fifo::Worker::new(128);
        fifo_rotate(&worker, rotation);
        let stealer = worker.stealer();

        worker.push(TestValue::new(1)).unwrap();
        worker.push(TestValue::new(2)).unwrap();
        worker.push(TestValue::new(3)).unwrap();
        worker.push(TestValue::new(4)).unwrap();

        assert_eq!(worker.pop().map(|e| *e), Some(1));
        assert_eq!(
            stealer.steal_and_pop(&worker, |_| 2).map(|(e, s)| (*e, s)),
            Ok((3, 1))
        );
        assert_eq!(worker.pop().map(|e| *e), Some(4));
        assert_eq!(worker.pop().map(|e| *e), Some(2));
        assert_eq!(worker.pop(), None);
    }
}

#[test]
fn lifo_self_steal() {
    const ROTATIONS: &[usize] = if cfg!(miri) {
        &[42]
    } else {
        &[0, 255, 256, 257, 65535, 65536, 65537]
    };

    for &rotation in ROTATIONS {
        let worker = lifo::Worker::new(128);
        lifo_rotate(&worker, rotation);
        let stealer = worker.stealer();

        worker.push(TestValue::new(1)).unwrap();
        worker.push(TestValue::new(2)).unwrap();
        worker.push(TestValue::new(3)).unwrap();
        worker.push(TestValue::new(4)).unwrap();

        assert_eq!(worker.pop().map(|e| *e), Some(4));
        assert_eq!(
            stealer.steal_and_pop(&worker, |_| 2).map(|(e, s)| (*e, s)),
            Ok((2, 1))
        );
        assert_eq!(worker.pop().map(|e| *e), Some(1));
        assert_eq!(worker.pop().map(|e| *e), Some(3));
        assert_eq!(worker.pop().map(|e| *e), None);
    }
}

#[test]
fn fifo_drain_steal() {
    const ROTATIONS: &[usize] = if cfg!(miri) {
        &[42]
    } else {
        &[0, 255, 256, 257, 65535, 65536, 65537]
    };

    for &rotation in ROTATIONS {
        let worker = fifo::Worker::new(128);
        let dummy_worker = fifo::Worker::new(128);
        let stealer = worker.stealer();
        fifo_rotate(&worker, rotation);

        worker.push(TestValue::new(1)).unwrap();
        worker.push(TestValue::new(2)).unwrap();
        worker.push(TestValue::new(3)).unwrap();
        worker.push(TestValue::new(4)).unwrap();

        assert_eq!(worker.pop().map(|e| *e), Some(1));
        let mut iter = worker.drain(|n| n - 1).unwrap();
        assert_eq!(
            stealer.steal_and_pop(&dummy_worker, |_| 1),
            Err(StealError::Busy)
        );
        assert_eq!(iter.next().map(|e| *e), Some(2));
        assert_eq!(
            stealer.steal_and_pop(&dummy_worker, |_| 1),
            Err(StealError::Busy)
        );
        assert_eq!(iter.next().map(|e| *e), Some(3));
        assert_eq!(
            stealer
                .steal_and_pop(&dummy_worker, |_| 1)
                .map(|(e, s)| (*e, s)),
            Ok((4, 0))
        );
        assert_eq!(iter.next(), None);
    }
}

#[test]
fn lifo_drain_steal() {
    const ROTATIONS: &[usize] = if cfg!(miri) {
        &[42]
    } else {
        &[0, 255, 256, 257, 65535, 65536, 65537]
    };

    for &rotation in ROTATIONS {
        let worker = lifo::Worker::new(128);
        let dummy_worker = lifo::Worker::new(128);
        let stealer = worker.stealer();
        lifo_rotate(&worker, rotation);

        worker.push(TestValue::new(1)).unwrap();
        worker.push(TestValue::new(2)).unwrap();
        worker.push(TestValue::new(3)).unwrap();
        worker.push(TestValue::new(4)).unwrap();

        assert_eq!(worker.pop().map(|e| *e), Some(4));
        let mut iter = worker.drain(|n| n - 1).unwrap();
        assert_eq!(
            stealer.steal_and_pop(&dummy_worker, |_| 1),
            Err(StealError::Busy)
        );
        assert_eq!(iter.next().map(|e| *e), Some(1));
        assert_eq!(
            stealer.steal_and_pop(&dummy_worker, |_| 1),
            Err(StealError::Busy)
        );
        assert_eq!(iter.next().map(|e| *e), Some(2));
        assert_eq!(
            stealer
                .steal_and_pop(&dummy_worker, |_| 1)
                .map(|(e, s)| (*e, s)),
            Ok((3, 0))
        );
        assert_eq!(iter.next(), None);
    }
}

#[test]
fn fifo_extend_basic() {
    const ROTATIONS: &[usize] = if cfg!(miri) {
        &[42]
    } else {
        &[0, 255, 256, 257, 65535, 65536, 65537]
    };

    for &rotation in ROTATIONS {
        let worker = fifo::Worker::new(128);
        fifo_rotate(&worker, rotation);

        let initial_capacity = worker.spare_capacity();
        worker.push(TestValue::new(1)).unwrap();
        worker.push(TestValue::new(2)).unwrap();
        worker.extend([TestValue::new(3), TestValue::new(4)]);

        assert_eq!(worker.spare_capacity(), initial_capacity - 4);
        assert_eq!(worker.pop().map(|e| *e), Some(1));
        assert_eq!(worker.pop().map(|e| *e), Some(2));
        assert_eq!(worker.pop().map(|e| *e), Some(3));
        assert_eq!(worker.pop().map(|e| *e), Some(4));
        assert_eq!(worker.pop(), None);
    }
}

#[test]
fn lifo_extend_basic() {
    const ROTATIONS: &[usize] = if cfg!(miri) {
        &[42]
    } else {
        &[0, 255, 256, 257, 65535, 65536, 65537]
    };

    for &rotation in ROTATIONS {
        let worker = lifo::Worker::new(128);
        lifo_rotate(&worker, rotation);

        let initial_capacity = worker.spare_capacity();
        worker.push(TestValue::new(1)).unwrap();
        worker.push(TestValue::new(2)).unwrap();
        worker.extend([TestValue::new(3), TestValue::new(4)]);

        assert_eq!(worker.spare_capacity(), initial_capacity - 4);
        assert_eq!(worker.pop().map(|e| *e), Some(4));
        assert_eq!(worker.pop().map(|e| *e), Some(3));
        assert_eq!(worker.pop().map(|e| *e), Some(2));
        assert_eq!(worker.pop().map(|e| *e), Some(1));
        assert_eq!(worker.pop(), None);
    }
}

#[test]
fn fifo_extend_overflow() {
    const ROTATIONS: &[usize] = if cfg!(miri) {
        &[42]
    } else {
        &[0, 255, 256, 257, 65535, 65536, 65537]
    };

    for &rotation in ROTATIONS {
        let worker = fifo::Worker::new(128);
        fifo_rotate(&worker, rotation);

        let initial_capacity = worker.spare_capacity();
        worker.push(1).unwrap();
        worker.push(2).unwrap();
        worker.extend(3..); // try to append infinitely many integers

        assert_eq!(worker.spare_capacity(), 0);
        for i in 1..=initial_capacity {
            assert_eq!(worker.pop(), Some(i));
        }
        assert_eq!(worker.pop(), None);
    }
}

#[test]
fn lifo_extend_overflow() {
    const ROTATIONS: &[usize] = if cfg!(miri) {
        &[42]
    } else {
        &[0, 255, 256, 257, 65535, 65536, 65537]
    };

    for &rotation in ROTATIONS {
        let worker = lifo::Worker::new(128);
        lifo_rotate(&worker, rotation);

        let initial_capacity = worker.spare_capacity();
        worker.push(1).unwrap();
        worker.push(2).unwrap();
        worker.extend(3..); // try to append infinitely many integers

        assert_eq!(worker.spare_capacity(), 0);
        for i in (1..=initial_capacity).rev() {
            assert_eq!(worker.pop(), Some(i));
        }
        assert_eq!(worker.pop(), None);
    }
}

macro_rules! multi_threaded_steal {
    ($flavor:ident, $test_name:ident) => {
        #[test]
        fn $test_name() {
            const N: usize = if cfg!(miri) { 200 } else { 10_000_000 };

            let counter = Arc::new(AtomicUsize::new(0));
            let worker = $flavor::Worker::new(128);
            let stealer = worker.stealer();

            let counter0 = counter.clone();
            let stealer1 = stealer.clone();
            let counter1 = counter.clone();
            let stealer2 = stealer;
            let counter2 = counter;

            // lifo::Worker thread.
            //
            // Push all numbers from 0 to N, popping one from time to time.
            let t0 = spawn(move || {
                let mut i = 0;
                let mut rng = oorandom::Rand32::new(0);
                let mut stats = vec![0; N];
                'outer: loop {
                    for _ in 0..rng.rand_range(1..10) {
                        while let Err(_) = worker.push(TestValue::new(i)) {}
                        i += 1;
                        if i == N {
                            break 'outer;
                        }
                    }
                    if let Some(j) = worker.pop() {
                        stats[*j] += 1;
                        counter0.fetch_add(1, Ordering::Relaxed);
                    }
                }

                stats
            });

            // Stealer threads.
            //
            // Repeatedly steal a random number of items.
            fn steal_periodically(
                stealer: $flavor::Stealer<TestValue<usize>>,
                counter: Arc<AtomicUsize>,
                rng_seed: u64,
            ) -> Vec<usize> {
                let mut stats = vec![0; N];
                let mut rng = oorandom::Rand32::new(rng_seed);
                let dest_worker = $flavor::Worker::new(128);

                loop {
                    if let Ok((i, _)) = stealer
                        .steal_and_pop(&dest_worker, |m| rng.rand_range(0..(m + 1) as u32) as usize)
                    {
                        stats[*i] += 1; // the popped item
                        counter.fetch_add(1, Ordering::Relaxed);
                        while let Some(j) = dest_worker.pop() {
                            stats[*j] += 1;
                            counter.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    let count = counter.load(Ordering::Relaxed);
                    if count == N {
                        break;
                    }
                    assert!(count < N);
                }

                stats
            }

            let t1 = spawn(move || steal_periodically(stealer1, counter1, 1));
            let t2 = spawn(move || steal_periodically(stealer2, counter2, 2));
            let mut stats = Vec::new();
            stats.push(t0.join().unwrap());
            stats.push(t1.join().unwrap());
            stats.push(t2.join().unwrap());
            for i in 0..N {
                let mut count = 0;
                for j in 0..stats.len() {
                    count += stats[j][i];
                }
                assert_eq!(count, 1);
            }
        }
    };
}
multi_threaded_steal!(fifo, fifo_multi_threaded_steal);
multi_threaded_steal!(lifo, lifo_multi_threaded_steal);

macro_rules! queue_capacity {
    ($flavor:ident, $test_name:ident) => {
        #[test]
        fn $test_name() {
            for (min_capacity, expected_capacity) in [(0, 1), (1, 1), (3, 4), (8, 8), (100, 128)] {
                let worker = $flavor::Worker::new(min_capacity);

                assert_eq!(worker.capacity(), expected_capacity);
                assert_eq!(worker.spare_capacity(), expected_capacity);
                for _ in 0..expected_capacity {
                    assert!(worker.push(TestValue::new(42)).is_ok())
                }
                assert!(worker.push(TestValue::new(42)).is_err());
                assert_eq!(worker.spare_capacity(), 0);
            }
        }
    };
}

queue_capacity!(fifo, fifo_queue_capacity);
queue_capacity!(lifo, lifo_queue_capacity);

#[derive(Debug)]
struct DropCounter {
    id: usize,
    drops: Arc<AtomicUsize>,
}

impl DropCounter {
    fn new(id: usize, drops: Arc<AtomicUsize>) -> Self {
        Self { id, drops }
    }
}

impl Drop for DropCounter {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::Relaxed);
    }
}

macro_rules! extend_segments {
    ($flavor:ident, $rotate:ident, $is_fifo:literal, $test_name:ident) => {
        #[test]
        fn $test_name() {
            let caps: &[usize] = if cfg!(miri) {
                &[1, 4, 8]
            } else {
                &[1, 4, 8, 16]
            };

            for &cap in caps {
                let rot_step = if cfg!(miri) { (cap / 2).max(1) } else { 1 };
                for rot in (0..cap).step_by(rot_step) {
                    // Empty iterator on empty queue must leave queue empty.
                    let worker = $flavor::Worker::<TestValue<usize>>::new(cap);
                    $rotate(&worker, rot);
                    worker.extend(std::iter::empty());
                    assert!(worker.is_empty());
                    assert_eq!(worker.spare_capacity(), cap);

                    // Preload 0..=cap items, then extend with counts covering
                    // empty, first-segment only, exact-boundary, wrap-around,
                    // and overflow.
                    for preload in [0, 1.min(cap), cap / 2, cap] {
                        for add in [0, 1, cap / 2, cap, cap + 3] {
                            let worker = $flavor::Worker::<TestValue<usize>>::new(cap);
                            $rotate(&worker, rot);

                            let mut expected = Vec::new();
                            for i in 0..preload {
                                worker.push(TestValue::new(i)).unwrap();
                                expected.push(i);
                            }

                            let free = cap - preload;
                            worker.extend((0..add).map(|i| TestValue::new(100 + i)));
                            let accepted = add.min(free);
                            for i in 0..accepted {
                                expected.push(100 + i);
                            }

                            assert_eq!(worker.spare_capacity(), cap - expected.len());
                            assert_eq!(worker.is_empty(), expected.is_empty());

                            let mut popped = Vec::new();
                            while let Some(v) = worker.pop() {
                                popped.push(*v);
                            }
                            if !$is_fifo {
                                expected.reverse();
                            }
                            assert_eq!(popped, expected);
                        }
                    }
                }
            }
        }
    };
}

extend_segments!(fifo, fifo_rotate, true, fifo_extend_segments);
extend_segments!(lifo, lifo_rotate, false, lifo_extend_segments);

macro_rules! drain_fold_and_drop {
    ($flavor:ident, $rotate:ident, $test_name:ident) => {
        #[test]
        fn $test_name() {
            const CAP: usize = 8;
            let rotations: &[usize] = if cfg!(miri) {
                &[0, 5]
            } else {
                &[0, 1, 3, 5, 7]
            };

            for &rot in rotations {
                // Fold across single-item, non-wrapping, and wrapping ranges,
                // checking that the stealer head is released on the last item.
                for total in 1..=CAP {
                    for drain_n in 1..=total {
                        for pre_next in 0..=drain_n {
                            let worker = $flavor::Worker::<TestValue<usize>>::new(CAP);
                            let dummy = $flavor::Worker::<TestValue<usize>>::new(CAP);
                            $rotate(&worker, rot);
                            for i in 0..total {
                                worker.push(TestValue::new(i)).unwrap();
                            }

                            let stealer = worker.stealer();
                            let mut drain = worker.drain(|_| drain_n).unwrap();
                            let mut collected = Vec::new();
                            for _ in 0..pre_next {
                                collected.push(*drain.next().unwrap());
                            }

                            let remaining = drain_n - pre_next;
                            let mut seen = 0usize;
                            collected = drain.fold(collected, |mut acc, v| {
                                seen += 1;
                                if seen < remaining {
                                    assert_eq!(
                                        stealer.steal_and_pop(&dummy, |_| 1),
                                        Err(StealError::Busy)
                                    );
                                } else if total > drain_n {
                                    assert!(stealer.steal_and_pop(&dummy, |_| 1).is_ok());
                                }
                                acc.push(*v);
                                acc
                            });

                            let expected: Vec<usize> = (0..drain_n).collect();
                            assert_eq!(collected, expected);
                        }
                    }
                }

                // Drop unconsumed and partially consumed drains for both
                // Copy (!needs_drop) and Drop-tracked elements across wrap.
                {
                    let worker = $flavor::Worker::<usize>::new(CAP);
                    let dummy = $flavor::Worker::<usize>::new(CAP);
                    $rotate(&worker, rot);
                    worker.extend(0..CAP);
                    let mut drain = worker.drain(|_| CAP - 1).unwrap();
                    assert_eq!(drain.next(), Some(0));
                    drop(drain);
                    assert_eq!(
                        worker.stealer().steal_and_pop(&dummy, |_| 1),
                        Ok((CAP - 1, 0))
                    );
                }
                {
                    let drops = Arc::new(AtomicUsize::new(0));
                    let worker = $flavor::Worker::<DropCounter>::new(CAP);
                    let dummy = $flavor::Worker::<DropCounter>::new(CAP);
                    for _ in 0..rot {
                        worker.push(DropCounter::new(0, drops.clone())).unwrap();
                        let _ = worker.pop();
                    }
                    drops.store(0, Ordering::Relaxed);
                    for i in 0..CAP {
                        worker.push(DropCounter::new(i, drops.clone())).unwrap();
                    }
                    {
                        let mut drain = worker.drain(|_| CAP - 1).unwrap();
                        let first = drain.next().unwrap();
                        assert_eq!(first.id, 0);
                        drop(first);
                        assert_eq!(drops.load(Ordering::Relaxed), 1);
                    }
                    assert_eq!(drops.load(Ordering::Relaxed), CAP - 1);
                    let (last, stolen) = worker.stealer().steal_and_pop(&dummy, |_| 1).unwrap();
                    assert_eq!((last.id, stolen), (CAP - 1, 0));
                    drop(last);
                    assert_eq!(drops.load(Ordering::Relaxed), CAP);
                }
            }
        }
    };
}

drain_fold_and_drop!(fifo, fifo_rotate, fifo_drain_fold_and_drop);
drain_fold_and_drop!(lifo, lifo_rotate, lifo_drain_fold_and_drop);

macro_rules! drain_fold_panic_safety {
    ($flavor:ident, $test_name:ident) => {
        #[test]
        fn $test_name() {
            const CAP: usize = 8;
            // Rotate by 6 so a 6-item drain spans first segment [6, 7] and
            // second segment [0, 1, 2] plus last item at [3].
            for panic_at in [0usize, 1, 2, 4, 5] {
                let drops = Arc::new(AtomicUsize::new(0));
                let worker = $flavor::Worker::<DropCounter>::new(CAP);
                let dummy = $flavor::Worker::<DropCounter>::new(CAP);
                for _ in 0..6 {
                    worker.push(DropCounter::new(999, drops.clone())).unwrap();
                    let _ = worker.stealer().steal_and_pop(&dummy, |_| 1).unwrap();
                }
                drops.store(0, Ordering::Relaxed);

                for i in 0..7 {
                    worker.push(DropCounter::new(i, drops.clone())).unwrap();
                }

                let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let drain = worker.drain(|_| 6).unwrap();
                    let mut idx = 0usize;
                    drain.fold((), |(), item| {
                        let cur = idx;
                        idx += 1;
                        assert_eq!(item.id, cur);
                        if cur == panic_at {
                            panic!("intentional fold panic at {}", cur);
                        }
                    });
                }));
                assert!(res.is_err());
                // All 6 drained items must have been dropped exactly once, and
                // the stealer head must have been released.
                assert_eq!(drops.load(Ordering::Relaxed), 6);
                let (remaining, extra) = worker.stealer().steal_and_pop(&dummy, |_| 1).unwrap();
                assert_eq!((remaining.id, extra), (6, 0));
                drop(remaining);
                assert_eq!(drops.load(Ordering::Relaxed), 7);
            }
        }
    };
}

drain_fold_panic_safety!(fifo, fifo_drain_fold_panic_safety);
drain_fold_panic_safety!(lifo, lifo_drain_fold_panic_safety);

macro_rules! pop_while_drain_active {
    ($flavor:ident, $rotate:ident, $is_fifo:literal, $test_name:ident) => {
        #[test]
        fn $test_name() {
            const CAP: usize = 8;
            let worker = $flavor::Worker::<TestValue<usize>>::new(CAP);
            let dummy = $flavor::Worker::<TestValue<usize>>::new(CAP);
            $rotate(&worker, 5);
            for i in 0..CAP {
                worker.push(TestValue::new(i)).unwrap();
            }

            let stealer = worker.stealer();
            // Book the oldest 3 items (0, 1, 2) for draining.
            let drain = worker.drain(|_| 3).unwrap();
            assert_eq!(stealer.steal(&dummy, |_| 1), Err(StealError::Busy));

            // Pop remaining 5 items while drain holds stealer_head.
            let mut popped = Vec::new();
            while let Some(v) = worker.pop() {
                popped.push(*v);
            }
            let expected: Vec<usize> = if $is_fifo {
                (3..CAP).collect()
            } else {
                (3..CAP).rev().collect()
            };
            assert_eq!(popped, expected);

            // Queue is empty to worker and stealer is still busy until drain
            // completes. In FIFO, popping cannot advance `stealer_head` while a
            // drain holds it, so spare capacity stays 0; in LIFO, popping
            // reclaims the 5 tail slots while the 3 drained slots stay booked.
            assert_eq!(worker.pop(), None);
            assert_eq!(stealer.steal(&dummy, |_| 1), Err(StealError::Busy));
            if $is_fifo {
                assert_eq!(worker.spare_capacity(), 0);
                assert!(worker.push(TestValue::new(99)).is_err());
            } else {
                assert_eq!(worker.spare_capacity(), CAP - 3);
            }

            let drained: Vec<usize> = drain.fold(Vec::new(), |mut acc, v| {
                acc.push(*v);
                acc
            });
            assert_eq!(drained, vec![0, 1, 2]);
            assert_eq!(worker.spare_capacity(), CAP);
            assert!(worker.push(TestValue::new(100)).is_ok());
            assert_eq!(
                stealer.steal_and_pop(&dummy, |_| 1).map(|(v, n)| (*v, n)),
                Ok((100, 0))
            );
        }
    };
}

pop_while_drain_active!(fifo, fifo_rotate, true, fifo_pop_while_drain_active);
pop_while_drain_active!(lifo, lifo_rotate, false, lifo_pop_while_drain_active);
