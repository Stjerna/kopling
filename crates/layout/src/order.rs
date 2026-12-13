//! Step 3: order each column so few links cross.
//!
//! Sweeps left to right, then right to left, sorting each column by the
//! average place of each node's links in the column before it (the
//! barycenter). The best order seen is kept. Then neighbours swap where
//! that crosses fewer links (greedy switch). The same as ELK, which also
//! starts from the input order.

/// Reorders `layers` in place, but not the `fixed` ones. Each edge,
/// (from, to, weight), joins a node to one in the next column. Nodes are
/// numbered across all columns.
pub(crate) fn minimize(layers: &mut [Vec<usize>], edges: &[(usize, usize, f64)], fixed: &[bool]) {
    let n = layers.iter().map(Vec::len).sum::<usize>();
    let mut left: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n];
    let mut right: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n];
    for &(u, v, w) in edges {
        right[u].push((v, w));
        left[v].push((u, w));
    }
    // From the input order, then from a few shuffles of it, as ELK does.
    // The same shuffles each time, so the same graph lays out the same.
    let mut best = layers.to_vec();
    let mut best_count = f64::INFINITY;
    let mut seed: u64 = 0x2545_f491_4f6c_dd1d;
    for start in 0..STARTS {
        let mut tried = layers.to_vec();
        if start > 0 {
            for (layer, _) in tried.iter_mut().zip(fixed).filter(|(_, f)| !**f) {
                for i in (1..layer.len()).rev() {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    layer.swap(i, (seed % (i as u64 + 1)) as usize);
                }
            }
        }
        let count = sweep(&mut tried, &left, &right, fixed);
        if count < best_count {
            (best, best_count) = (tried, count);
        }
        if best_count == 0.0 {
            break;
        }
    }
    layers.clone_from_slice(&best);
}

/// Starting orders tried.
const STARTS: usize = 8;

/// Sweeps from the order `layers` has, and leaves the best order seen.
/// Returns its crossings.
fn sweep(
    layers: &mut [Vec<usize>],
    left: &[Vec<(usize, f64)>],
    right: &[Vec<(usize, f64)>],
    fixed: &[bool],
) -> f64 {
    let n = left.len();
    let mut pos = vec![0usize; n];
    let mark = |layers: &[Vec<usize>], pos: &mut [usize]| {
        for layer in layers {
            for (i, &v) in layer.iter().enumerate() {
                pos[v] = i;
            }
        }
    };
    mark(layers, &mut pos);

    let mut best = layers.to_vec();
    let mut best_count = crossings(layers, right, &pos);
    let mut stale = 0;
    for _ in 0..SWEEPS {
        if best_count == 0.0 {
            break;
        }
        for (i, layer) in layers.iter_mut().enumerate().skip(1) {
            if !fixed[i] {
                sort_by_barycenter(layer, left, &mut pos);
            }
        }
        for i in (0..layers.len().saturating_sub(1)).rev() {
            if !fixed[i] {
                sort_by_barycenter(&mut layers[i], right, &mut pos);
            }
        }
        let count = crossings(layers, right, &pos);
        if count < best_count {
            best_count = count;
            best = layers.to_vec();
            stale = 0;
        } else {
            stale += 1;
            if stale >= 3 {
                break;
            }
        }
    }
    layers.clone_from_slice(&best);
    mark(layers, &mut pos);
    greedy_switch(layers, left, right, &mut pos, fixed);
    crossings(layers, right, &pos)
}

/// Sweeps at most. Small graphs settle in two or three.
const SWEEPS: usize = 12;

/// Sorts `layer` by the average place of each node's neighbours in
/// `side`. A node with none keeps its place. Ties keep their order.
fn sort_by_barycenter(layer: &mut [usize], side: &[Vec<(usize, f64)>], pos: &mut [usize]) {
    let mut keyed: Vec<(f64, usize, usize)> = layer
        .iter()
        .map(|&v| {
            let (sum, weight) = side[v]
                .iter()
                .fold((0.0, 0.0), |(s, t), &(u, w)| (s + w * pos[u] as f64, t + w));
            let key = if weight > 0.0 {
                sum / weight
            } else {
                pos[v] as f64
            };
            (key, pos[v], v)
        })
        .collect();
    keyed.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    for (i, &(_, _, v)) in keyed.iter().enumerate() {
        layer[i] = v;
        pos[v] = i;
    }
}

/// Crossings between all neighbouring columns, weighted.
fn crossings(layers: &[Vec<usize>], right: &[Vec<(usize, f64)>], pos: &[usize]) -> f64 {
    let mut total = 0.0;
    for layer in layers {
        let edges: Vec<(usize, usize, f64)> = layer
            .iter()
            .flat_map(|&u| right[u].iter().map(move |&(v, w)| (u, v, w)))
            .collect();
        for (i, &(a, b, w)) in edges.iter().enumerate() {
            for &(c, d, x) in &edges[i + 1..] {
                if (pos[a] < pos[c] && pos[b] > pos[d]) || (pos[a] > pos[c] && pos[b] < pos[d]) {
                    total += w * x;
                }
            }
        }
    }
    total
}

/// Crossings between the links of `a` and those of `b` on one side, if
/// `a` sits above `b`.
fn pair_crossings(a: usize, b: usize, side: &[Vec<(usize, f64)>], pos: &[usize]) -> f64 {
    let mut total = 0.0;
    for &(u, w) in &side[a] {
        for &(v, x) in &side[b] {
            if pos[u] > pos[v] {
                total += w * x;
            }
        }
    }
    total
}

/// Swaps neighbours in a column while that crosses fewer links.
fn greedy_switch(
    layers: &mut [Vec<usize>],
    left: &[Vec<(usize, f64)>],
    right: &[Vec<(usize, f64)>],
    pos: &mut [usize],
    fixed: &[bool],
) {
    let cost = |a: usize, b: usize, pos: &[usize]| {
        pair_crossings(a, b, left, pos) + pair_crossings(a, b, right, pos)
    };
    for _ in 0..SWEEPS {
        let mut swapped = false;
        for (layer, _) in layers.iter_mut().zip(fixed).filter(|(_, f)| !**f) {
            for i in 0..layer.len().saturating_sub(1) {
                let (a, b) = (layer[i], layer[i + 1]);
                if cost(b, a, pos) < cost(a, b, pos) {
                    layer.swap(i, i + 1);
                    (pos[a], pos[b]) = (i + 1, i);
                    swapped = true;
                }
            }
        }
        if !swapped {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uncrosses_two_links() {
        // 0 → 3 and 1 → 2 cross; one column has to flip.
        let mut layers = vec![vec![0, 1], vec![2, 3]];
        minimize(&mut layers, &[(0, 3, 1.0), (1, 2, 1.0)], &[false, false]);
        let pos = |v: usize| {
            layers
                .iter()
                .find_map(|l| l.iter().position(|&x| x == v))
                .unwrap()
        };
        assert_eq!(pos(0) < pos(1), pos(3) < pos(2));
    }

    #[test]
    fn keeps_the_input_order_when_nothing_crosses() {
        let mut layers = vec![vec![0, 1, 2], vec![3]];
        minimize(&mut layers, &[(0, 3, 1.0), (2, 3, 1.0)], &[false, false]);
        assert_eq!(layers, vec![vec![0, 1, 2], vec![3]]);
    }
}
