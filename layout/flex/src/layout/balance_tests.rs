use super::{balance::Balance, U};
use alloc::vec::Vec;

fn breaks(sizes: &[i64], limit: i32, gap: i32) -> Vec<usize> {
    let mut job = Balance::default();
    job.reset(sizes.len(), U::from_raw(limit), U::from_raw(gap));
    let mut steps = 0;
    while !job.step(|i| sizes[i]) {
        steps += 1;
        assert!(steps <= sizes.len() * (8 + sizes.len().ilog2() as usize * 2));
    }
    let mut ends = Vec::new();
    let mut i = 0;
    while i < sizes.len() {
        let end = job.end(i);
        assert!(end > i && end <= sizes.len());
        ends.push(end);
        i = end;
    }
    ends
}

// Enumerate every partition independently of the greedy count and
// midpoint search. Later break indices win ties in source order.
#[test]
fn balanced_breaks_minimize_error_over_all_minimum_line_partitions() {
    use core::cmp::Reverse;
    for (limit, gap) in [(4, 0), (5, 1)] {
        for mut code in 0..4usize.pow(5) {
            let sizes = [(); 5].map(|_| {
                let width = [0, 1, 3, 6][code % 4];
                code /= 4;
                width
            });
            let (_, _, Reverse(best)) = (0..16)
                .filter_map(|mask| {
                    let mut ends = Vec::new();
                    let mut start = 0;
                    let mut cost = 0;
                    for end in 1..=5 {
                        if end < 5 && mask & (1 << (end - 1)) == 0 {
                            continue;
                        }
                        let gaps = end - start - 1;
                        let used =
                            sizes[start..end].iter().sum::<i64>() + gaps as i64 * i64::from(gap);
                        let slack = i64::from(limit) - used;
                        if gaps > 0 && slack < 0 {
                            return None;
                        }
                        ends.push(end);
                        cost += slack * slack;
                        start = end;
                    }
                    Some((ends.len(), cost, Reverse(ends)))
                })
                .min()
                .unwrap();
            assert_eq!(breaks(&sizes, limit, gap), best, "{sizes:?}, gap {gap}");
        }
    }
}

#[test]
fn a_reused_search_discards_each_interrupted_partition() {
    let mut job = Balance::default();
    for budget in 0.. {
        job.reset(6, U::from_raw(3), U::ZERO);
        if (0..budget).any(|_| job.step(|_| 1)) {
            break;
        }
        job.reset(3, U::from_raw(4), U::from_raw(1));
        while !job.step(|_| 1) {}
        assert_eq!((job.end(0), job.end(2)), (2, 3));
    }
}

#[test]
fn long_lines_bound_the_search_and_wide_items_do_not_saturate_the_score() {
    assert_eq!(breaks(&[1; 4096], 4095, 0), [2048, 4096]);
    let wide = i64::from(i32::MAX);
    assert_eq!(breaks(&[4 * wide, wide, 0, 1], i32::MAX, 0), [1, 3, 4]);
}
