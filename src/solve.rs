//! Direct solver for the flattening systems: the matrix is factored once (LDLᵀ, with an order
//! that keeps the factor small on surface meshes), then every solve is two quick sweeps.

const NONE: usize = usize::MAX;

/// Order the nodes of a graph by cutting it in halves again and again: the nodes of each cut
/// go after both halves, so the halves never fill each other in.
pub fn order(nb: &[Vec<usize>]) -> Vec<usize> {
    let n = nb.len();
    let mut out = Vec::with_capacity(n);
    // part[v]: the part v is in now
    let mut part = vec![0usize; n];
    let mut next = 1;
    let mut level = vec![NONE; n];
    enum Job {
        Split(usize, Vec<usize>),
        Put(Vec<usize>),
    }
    let mut jobs = vec![Job::Split(0, (0..n).collect())];
    while let Some(j) = jobs.pop() {
        let (id, nodes) = match j {
            Job::Put(v) => {
                out.extend(v);
                continue;
            }
            Job::Split(id, nodes) => (id, nodes),
        };
        if nodes.len() <= 24 {
            out.extend(nodes);
            continue;
        }
        let walk = |from: usize, level: &mut [usize]| -> Vec<usize> {
            nodes.iter().for_each(|&v| level[v] = NONE);
            level[from] = 0;
            let mut q = vec![from];
            let mut i = 0;
            while i < q.len() {
                let v = q[i];
                i += 1;
                for &w in &nb[v] {
                    if part[w] == id && level[w] == NONE {
                        level[w] = level[v] + 1;
                        q.push(w);
                    }
                }
            }
            q
        };
        // from one far end to the other
        let q = walk(nodes[0], &mut level);
        let q = walk(*q.last().unwrap(), &mut level);
        let rest: Vec<usize> = nodes.iter().copied().filter(|&v| level[v] == NONE).collect();
        let deep = level[*q.last().unwrap()];
        let mid = level[q[q.len() / 2]];
        if rest.is_empty() && deep < 2 {
            out.extend(nodes);
            continue;
        }
        let (mut a, mut b, mut cut) = (Vec::new(), Vec::new(), Vec::new());
        if !rest.is_empty() {
            (a, b) = (q, rest);
        } else {
            let mid = mid.clamp(1, deep - 1);
            for v in q {
                match level[v].cmp(&mid) {
                    std::cmp::Ordering::Less => a.push(v),
                    std::cmp::Ordering::Equal => cut.push(v),
                    std::cmp::Ordering::Greater => b.push(v),
                }
            }
        }
        cut.iter().for_each(|&v| part[v] = NONE);
        jobs.push(Job::Put(cut));
        for h in [a, b] {
            h.iter().for_each(|&v| part[v] = next);
            jobs.push(Job::Split(next, h));
            next += 1;
        }
    }
    out
}

pub struct Ldl {
    /// perm[k] = unknown handled k-th
    perm: Vec<usize>,
    lp: Vec<usize>,
    li: Vec<u32>,
    lx: Vec<f64>,
    d: Vec<f64>,
}

impl Ldl {
    /// Factor the symmetric positive matrix with diagonal `diag` and the off-diagonal entries
    /// `off` = (i, j, value), each pair once (the same pair may repeat: values add up).
    /// None when the matrix is not positive.
    pub fn new(diag: &[f64], off: &[(usize, usize, f64)], perm: Vec<usize>) -> Option<Ldl> {
        let n = diag.len();
        let mut inv = vec![0usize; n];
        perm.iter().enumerate().for_each(|(k, &v)| inv[v] = k);
        // upper half by columns: rows above the diagonal
        let mut up = vec![0usize; n + 1];
        for &(i, j, _) in off {
            up[inv[i].max(inv[j]) + 1] += 1;
        }
        for k in 0..n {
            up[k + 1] += up[k];
        }
        let mut at = up.clone();
        let mut ui = vec![0usize; off.len()];
        let mut ux = vec![0.0; off.len()];
        for &(i, j, v) in off {
            let (a, b) = (inv[i].min(inv[j]), inv[i].max(inv[j]));
            ui[at[b]] = a;
            ux[at[b]] = v;
            at[b] += 1;
        }
        // shape of the factor
        let mut parent = vec![NONE; n];
        let mut flag = vec![NONE; n];
        let mut count = vec![0usize; n];
        for k in 0..n {
            flag[k] = k;
            for &i0 in &ui[up[k]..up[k + 1]] {
                let mut i = i0;
                while flag[i] != k {
                    if parent[i] == NONE {
                        parent[i] = k;
                    }
                    count[i] += 1;
                    flag[i] = k;
                    i = parent[i];
                }
            }
        }
        let mut lp = vec![0usize; n + 1];
        for k in 0..n {
            lp[k + 1] = lp[k] + count[k];
        }
        let mut li = vec![0u32; lp[n]];
        let mut lx = vec![0.0; lp[n]];
        let mut d = vec![0.0; n];
        let mut y = vec![0.0; n];
        let mut pat = vec![0usize; n];
        count.iter_mut().for_each(|c| *c = 0);
        flag.iter_mut().for_each(|f| *f = NONE);
        for k in 0..n {
            let mut top = n;
            flag[k] = k;
            for p in up[k]..up[k + 1] {
                let mut i = ui[p];
                y[i] += ux[p];
                let mut len = 0;
                while flag[i] != k {
                    pat[len] = i;
                    len += 1;
                    flag[i] = k;
                    i = parent[i];
                }
                while len > 0 {
                    top -= 1;
                    len -= 1;
                    pat[top] = pat[len];
                }
            }
            let mut dk = diag[perm[k]];
            for &i in &pat[top..n] {
                let yi = std::mem::take(&mut y[i]);
                let (a, b) = (lp[i], lp[i] + count[i]);
                for (&r, &v) in li[a..b].iter().zip(&lx[a..b]) {
                    y[r as usize] -= v * yi;
                }
                let l = yi / d[i];
                dk -= l * yi;
                li[b] = k as u32;
                lx[b] = l;
                count[i] += 1;
            }
            if !(dk > 0.0) || !dk.is_finite() {
                return None;
            }
            d[k] = dk;
        }
        Some(Ldl { perm, lp, li, lx, d })
    }

    pub fn solve(&self, b: &mut [f64]) {
        let n = self.d.len();
        let mut x: Vec<f64> = self.perm.iter().map(|&v| b[v]).collect();
        for k in 0..n {
            let xk = x[k];
            for p in self.lp[k]..self.lp[k + 1] {
                x[self.li[p] as usize] -= self.lx[p] * xk;
            }
        }
        for k in (0..n).rev() {
            let mut s = x[k] / self.d[k];
            for p in self.lp[k]..self.lp[k + 1] {
                s -= self.lx[p] * x[self.li[p] as usize];
            }
            x[k] = s;
        }
        for (k, &v) in self.perm.iter().enumerate() {
            b[v] = x[k];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solves_a_grid_exactly() {
        let (w, h) = (37, 23);
        let n = w * h;
        let mut off = Vec::new();
        let mut nb = vec![Vec::new(); n];
        let mut diag = vec![0.01; n];
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                for j in [(x + 1 < w).then(|| i + 1), (y + 1 < h).then(|| i + w)].into_iter().flatten() {
                    let v = 1.0 + ((i * 7 + j) % 5) as f64;
                    // given in two halves: repeated pairs add up
                    off.extend([(i, j, -v * 0.5), (j, i, -v * 0.5)]);
                    diag[i] += v;
                    diag[j] += v;
                    nb[i].push(j);
                    nb[j].push(i);
                }
            }
        }
        let perm = order(&nb);
        let mut seen = perm.clone();
        seen.sort();
        assert_eq!(seen, (0..n).collect::<Vec<_>>());
        let want: Vec<f64> = (0..n).map(|i| ((i * 31) % 17) as f64 - 8.0).collect();
        let mut b: Vec<f64> = (0..n).map(|i| diag[i] * want[i]).collect();
        for &(i, j, v) in &off {
            b[i] += v * want[j];
            b[j] += v * want[i];
        }
        Ldl::new(&diag, &off, perm).unwrap().solve(&mut b);
        assert!(b.iter().zip(&want).all(|(a, b)| (a - b).abs() < 1e-8));
        // and it says so when the matrix is not positive
        assert!(Ldl::new(&[1.0, 1.0], &[(0, 1, 2.0)], vec![0, 1]).is_none());
    }
}
