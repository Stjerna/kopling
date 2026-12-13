//! Step 2: put each card in a column, so every link points right.
//!
//! It starts with each card as far left as its links allow. Then each card
//! moves, within the columns its links allow, to where its links are
//! shortest. Links out of the box pull a card right; links in pull it
//! left. ELK uses network simplex, which finds the shortest total; this
//! gets close on graphs our size, in a fraction of the code.

/// A column for each node, from 0, with no empty columns. `edges` must
/// have no circles. `west` and `east` weigh the links coming into each
/// node from the box's left side, and going out its right.
pub(crate) fn assign(
    n: usize,
    edges: &[(usize, usize, f64)],
    west: &[f64],
    east: &[f64],
) -> Vec<usize> {
    let mut before: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut after: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut pull = vec![0.0; n];
    for &(u, v, w) in edges {
        after[u].push(v);
        before[v].push(u);
        pull[u] -= w;
        pull[v] += w;
    }
    for v in 0..n {
        pull[v] += west[v] - east[v];
    }

    let order = topological(n, &before, &after);
    let mut layer = vec![0; n];
    for &v in &order {
        layer[v] = before[v].iter().map(|&u| layer[u] + 1).max().unwrap_or(0);
    }
    let last = layer.iter().copied().max().unwrap_or(0);

    // Each move makes the links shorter in total, so this ends. The cap
    // is only a guard.
    for _ in 0..n.max(1) * 4 {
        let mut moved = false;
        for &v in &order {
            let lo = before[v].iter().map(|&u| layer[u] + 1).max().unwrap_or(0);
            let hi = after[v].iter().map(|&u| layer[u] - 1).min().unwrap_or(last);
            let to = if pull[v] > 0.0 {
                lo
            } else if pull[v] < 0.0 {
                hi
            } else {
                layer[v]
            };
            if to != layer[v] {
                layer[v] = to;
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }

    // Close up columns left empty by the moves.
    let mut used: Vec<usize> = layer.clone();
    used.sort_unstable();
    used.dedup();
    layer
        .iter()
        .map(|l| used.binary_search(l).expect("used has every layer"))
        .collect()
}

/// The nodes, each after every node with a link to it. Ties go to the
/// first in the input order.
fn topological(n: usize, before: &[Vec<usize>], after: &[Vec<usize>]) -> Vec<usize> {
    let mut waiting: Vec<usize> = before.iter().map(Vec::len).collect();
    let mut ready: std::collections::BTreeSet<usize> =
        (0..n).filter(|&v| waiting[v] == 0).collect();
    let mut order = Vec::with_capacity(n);
    while let Some(v) = ready.pop_first() {
        order.push(v);
        for &u in &after[v] {
            waiting[u] -= 1;
            if waiting[u] == 0 {
                ready.insert(u);
            }
        }
    }
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chain_runs_left_to_right() {
        assert_eq!(
            assign(3, &[(0, 1, 1.0), (1, 2, 1.0)], &[0.0; 3], &[0.0; 3]),
            vec![0, 1, 2]
        );
    }

    #[test]
    fn a_source_moves_next_to_what_it_links_to() {
        // 0 → 1 → 2, and 3 → 2. Longest path puts 3 in column 0; its link
        // is shorter in column 1.
        let edges = [(0, 1, 1.0), (1, 2, 1.0), (3, 2, 1.0)];
        assert_eq!(assign(4, &edges, &[0.0; 4], &[0.0; 4]), vec![0, 1, 2, 1]);
    }

    #[test]
    fn links_out_of_the_box_pull_a_card_right() {
        // 0 → 1 → 2, and 0 → 3, where 3 has two links out of the box.
        let edges = [(0, 1, 1.0), (1, 2, 1.0), (0, 3, 1.0)];
        let east = [0.0, 0.0, 0.0, 2.0];
        assert_eq!(assign(4, &edges, &[0.0; 4], &east), vec![0, 1, 2, 2]);
    }
}
