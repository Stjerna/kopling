//! Step 1: links that go in a circle can't all point right, so some are
//! turned around, as few as it can by weight.
//!
//! Eades' greedy method: nodes with no links in go first, nodes with no
//! links out go last, and otherwise the node with the most weight out
//! over in goes first. Links that point back in that order turn. Ties go
//! to the input order, as ELK's `considerModelOrder` does.

/// `edges` as (from, to, weight), with no circles. Two links that end up
/// the same way are merged, their weights added.
pub(crate) fn acyclic(n: usize, edges: &[(usize, usize, f64)]) -> Vec<(usize, usize, f64)> {
    let rank = greedy_order(n, edges);
    let mut out: Vec<(usize, usize, f64)> = Vec::new();
    for &(u, v, w) in edges {
        let (u, v) = if rank[u] > rank[v] { (v, u) } else { (u, v) };
        match out.iter_mut().find(|e| e.0 == u && e.1 == v) {
            Some(e) => e.2 += w,
            None => out.push((u, v, w)),
        }
    }
    out
}

/// Each node's place in an order where little weight points back.
fn greedy_order(n: usize, edges: &[(usize, usize, f64)]) -> Vec<usize> {
    let mut weight_in = vec![0.0; n];
    let mut weight_out = vec![0.0; n];
    let mut count_in = vec![0usize; n];
    let mut count_out = vec![0usize; n];
    let mut ins: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n];
    let mut outs: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n];
    for &(u, v, w) in edges {
        if u == v {
            continue;
        }
        weight_out[u] += w;
        weight_in[v] += w;
        count_out[u] += 1;
        count_in[v] += 1;
        outs[u].push((v, w));
        ins[v].push((u, w));
    }
    let mut done = vec![false; n];
    let mut front: Vec<usize> = Vec::new();
    let mut back: Vec<usize> = Vec::new();
    for _ in 0..n {
        let left = || (0..n).filter(|&v| !done[v]);
        // Sources first, then sinks, then the node that gains most.
        let pick = if let Some(v) = left().find(|&v| count_in[v] == 0) {
            front.push(v);
            v
        } else if let Some(v) = left().find(|&v| count_out[v] == 0) {
            back.push(v);
            v
        } else {
            let gain = |v: usize| weight_out[v] - weight_in[v];
            let v = left()
                .reduce(|b, v| if gain(b) >= gain(v) { b } else { v })
                .expect("one node a round, so one is left");
            front.push(v);
            v
        };
        done[pick] = true;
        for &(u, w) in &outs[pick] {
            weight_in[u] -= w;
            count_in[u] -= 1;
        }
        for &(u, w) in &ins[pick] {
            weight_out[u] -= w;
            count_out[u] -= 1;
        }
    }
    let mut rank = vec![0; n];
    for (i, &v) in front.iter().chain(back.iter().rev()).enumerate() {
        rank[v] = i;
    }
    rank
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_the_link_that_points_back_in_a_circle() {
        let edges = acyclic(3, &[(0, 1, 1.0), (1, 2, 1.0), (2, 0, 1.0)]);
        assert_eq!(edges, vec![(0, 1, 1.0), (1, 2, 1.0), (0, 2, 1.0)]);
    }

    #[test]
    fn leaves_a_backward_link_outside_a_circle() {
        assert_eq!(acyclic(2, &[(1, 0, 1.0)]), vec![(1, 0, 1.0)]);
    }

    #[test]
    fn turns_the_lighter_way_of_a_pair() {
        assert_eq!(acyclic(2, &[(0, 1, 1.0), (1, 0, 5.0)]), vec![(1, 0, 6.0)]);
    }
}
