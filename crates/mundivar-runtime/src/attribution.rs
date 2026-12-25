//! Shapley-value attribution of a numeric change to a set of players.
//!
//! The caller supplies `value(mask)`: the target evaluated with the players in
//! `mask` switched to their "after" state and every other player left in the
//! "before" state. `value(0)` is the before result, `value(full)` the after
//! result, and the Shapley values always sum to `value(full) - value(0)`.

use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
pub enum Method {
    /// Every coalition was evaluated.
    Exact { evaluations: usize },
    /// Random permutations were sampled; `std_err` is per player.
    Sampled {
        permutations: usize,
        seed: u64,
        evaluations: usize,
        std_err: Vec<f64>,
    },
}

#[derive(Debug, Clone)]
pub struct Attribution {
    pub shapley: Vec<f64>,
    /// Effect of switching only this player.
    pub alone: Vec<f64>,
    pub before: f64,
    pub after: f64,
    pub method: Method,
}

impl Attribution {
    pub fn total(&self) -> f64 {
        self.after - self.before
    }
    /// Total change not explained by one-at-a-time effects.
    pub fn interaction(&self) -> f64 {
        self.total() - self.alone.iter().sum::<f64>()
    }
}

/// Above this many players exact enumeration (2^n evaluations) is replaced
/// by permutation sampling.
pub const EXACT_LIMIT: usize = 12;
pub const SAMPLED_PERMUTATIONS: usize = 256;
pub const SAMPLING_SEED: u64 = 0x5EED_A7E0;

pub fn attribute<E>(n: usize, mut value: impl FnMut(u64) -> Result<f64, E>) -> Result<Attribution, E> {
    let full: u64 = if n == 64 { u64::MAX } else { (1u64 << n) - 1 };
    let mut memo: HashMap<u64, f64> = HashMap::new();
    let mut eval = |mask: u64, memo: &mut HashMap<u64, f64>| -> Result<f64, E> {
        if let Some(v) = memo.get(&mask) {
            return Ok(*v);
        }
        let v = value(mask)?;
        memo.insert(mask, v);
        Ok(v)
    };
    let before = eval(0, &mut memo)?;
    let after = eval(full, &mut memo)?;
    let mut alone = Vec::with_capacity(n);
    for i in 0..n {
        alone.push(eval(1 << i, &mut memo)? - before);
    }

    if n <= EXACT_LIMIT {
        // weight(s) = s! (n - s - 1)! / n!
        let fact: Vec<f64> = (0..=n)
            .scan(1.0, |acc, k| {
                if k > 0 {
                    *acc *= k as f64;
                }
                Some(*acc)
            })
            .collect();
        let mut shapley = vec![0.0; n];
        for mask in 0..=full {
            let v = eval(mask, &mut memo)?;
            let s = mask.count_ones() as usize;
            for (i, phi) in shapley.iter_mut().enumerate() {
                if mask & (1 << i) != 0 {
                    continue;
                }
                let with = eval(mask | (1 << i), &mut memo)?;
                *phi += fact[s] * fact[n - s - 1] / fact[n] * (with - v);
            }
        }
        return Ok(Attribution {
            shapley,
            alone,
            before,
            after,
            method: Method::Exact {
                evaluations: memo.len(),
            },
        });
    }

    // Permutation sampling with a fixed seed so reports are reproducible.
    let mut rng = SAMPLING_SEED;
    let mut next = || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng
    };
    let mut sums = vec![0.0; n];
    let mut sq = vec![0.0; n];
    let mut order: Vec<usize> = (0..n).collect();
    for _ in 0..SAMPLED_PERMUTATIONS {
        for i in (1..n).rev() {
            let j = (next() % (i as u64 + 1)) as usize;
            order.swap(i, j);
        }
        let mut mask = 0u64;
        let mut prev = before;
        for &p in &order {
            mask |= 1 << p;
            let v = eval(mask, &mut memo)?;
            let m = v - prev;
            sums[p] += m;
            sq[p] += m * m;
            prev = v;
        }
    }
    let k = SAMPLED_PERMUTATIONS as f64;
    let shapley: Vec<f64> = sums.iter().map(|s| s / k).collect();
    let std_err = (0..n)
        .map(|i| {
            let mean = shapley[i];
            let var = (sq[i] / k - mean * mean).max(0.0) * k / (k - 1.0);
            (var / k).sqrt()
        })
        .collect();
    Ok(Attribution {
        shapley,
        alone,
        before,
        after,
        method: Method::Sampled {
            permutations: SAMPLED_PERMUTATIONS,
            seed: SAMPLING_SEED,
            evaluations: memo.len(),
            std_err,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn additive_function_gives_individual_effects() {
        // f = 3a + 5b with a: 0->1, b: 0->2
        let a = attribute::<()>(2, |m| {
            let a = if m & 1 != 0 { 1.0 } else { 0.0 };
            let b = if m & 2 != 0 { 2.0 } else { 0.0 };
            Ok(3.0 * a + 5.0 * b)
        })
        .unwrap();
        assert_eq!(a.shapley, vec![3.0, 10.0]);
        assert!(a.interaction().abs() < 1e-12);
    }

    #[test]
    fn product_splits_interaction_equally() {
        // f = a * b, a: 1->2, b: 1->3. Total 5, alone 1 and 2, interaction 2.
        let a = attribute::<()>(2, |m| {
            let a = if m & 1 != 0 { 2.0 } else { 1.0 };
            let b = if m & 2 != 0 { 3.0 } else { 1.0 };
            Ok(a * b)
        })
        .unwrap();
        assert!((a.shapley[0] - 2.0).abs() < 1e-12);
        assert!((a.shapley[1] - 3.0).abs() < 1e-12);
        assert!((a.interaction() - 2.0).abs() < 1e-12);
    }

    #[test]
    fn efficiency_holds_for_many_players_exact_and_sampled() {
        for n in [5usize, 14] {
            let f = |m: u64| -> Result<f64, ()> {
                let mut s = 0.0;
                let mut p = 1.0;
                for i in 0..n {
                    if m & (1 << i) != 0 {
                        s += i as f64;
                        p *= 1.1;
                    }
                }
                Ok(s * p)
            };
            let a = attribute(n, f).unwrap();
            let sum: f64 = a.shapley.iter().sum();
            if n <= EXACT_LIMIT {
                assert!((sum - a.total()).abs() < 1e-9);
            } else {
                // each permutation telescopes to the total, so the mean does too
                assert!((sum - a.total()).abs() < 1e-6, "{sum} vs {}", a.total());
                assert!(matches!(a.method, Method::Sampled { .. }));
            }
        }
    }
}
