//! Port of `ezdxf.math.clustering` (`dbscan`; `k_means` follows).
//!
//! Set processing order mirrors the oracle structure (seed, expand via
//! sphere neighbors) but iterates point indices in order rather than
//! CPython set-pop order; the parity fixtures prove the partition does
//! not depend on that order (shuffle-stability check in the test).

use crate::constructions::GeoError;
use crate::rtree::RTree;
use crate::Vec3;
use std::collections::{BTreeSet, HashMap, HashSet};

fn bits(p: Vec3) -> [u64; 3] {
    [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()]
}

/// Mirrors `dbscan(points, radius=..., min_points=..., max_node_size=...)`.
/// Returns clusters in formation order; the caller compares
/// order-insensitively.
pub fn dbscan(
    points: Vec<Vec3>,
    radius: f64,
    min_points: usize,
    max_node_size: usize,
) -> Result<Vec<Vec<Vec3>>, GeoError> {
    if min_points < 2 {
        return Err(GeoError::Value);
    }
    // `set(points)`: dedup by exact coordinates, first occurrence wins
    // for the representative (equal coordinates are interchangeable).
    let mut uniq: Vec<Vec3> = vec![];
    let mut seen: HashSet<[u64; 3]> = HashSet::new();
    for p in points {
        if seen.insert(bits(p)) {
            uniq.push(p);
        }
    }
    let tree = RTree::new(uniq.clone(), max_node_size)?;
    let index_of: HashMap<[u64; 3], usize> =
        uniq.iter().enumerate().map(|(i, p)| (bits(*p), i)).collect();

    let neighbors = |chk: Vec3| -> HashSet<usize> {
        tree.points_in_sphere(chk, radius)
            .into_iter()
            .map(|p| index_of[&bits(p)])
            .collect()
    };

    let mut remaining: BTreeSet<usize> = (0..uniq.len()).collect();
    let mut clusters: Vec<BTreeSet<usize>> = vec![];
    while let Some(&seed) = remaining.iter().next() {
        remaining.remove(&seed);
        let mut todo: BTreeSet<usize> = [seed].into_iter().collect();
        let mut cluster: BTreeSet<usize> = [seed].into_iter().collect();
        while let Some(&chk) = todo.iter().next() {
            todo.remove(&chk);
            let nbrs = neighbors(uniq[chk]);
            if nbrs.len() < min_points {
                continue;
            }
            cluster.insert(chk);
            remaining.remove(&chk);
            for n in nbrs {
                if remaining.contains(&n) {
                    todo.insert(n);
                }
            }
        }
        clusters.push(cluster);
    }
    Ok(clusters
        .into_iter()
        .map(|c| c.into_iter().map(|i| uniq[i]).collect())
        .collect())
}
