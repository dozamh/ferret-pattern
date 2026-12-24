//! Pieces that mirror each other across the middle of the model.

use super::*;

impl App {
    /// The piece on the other side of the model, while the mirror is on. None for pieces that lie
    /// across the middle and for pieces without a match there.
    pub(super) fn mirror_piece(&self, i: usize) -> Option<usize> {
        let isl = self.islands.get(i).filter(|i| self.sym_on && !i.tris.is_empty())?;
        let s = self.cut_surf();
        let m = &self.mesh;
        let far = self.surf.diag * 0.05;
        let (mut votes, mut n) = (HashMap::<usize, usize>::new(), 0);
        for &t in isl.tris.iter().step_by((isl.tris.len() / 48).max(1)) {
            let c = m.tris[t].iter().fold([0.0; 3], |c, &v| mesh::add(c, mesh::scale(m.pos[v], 1.0 / 3.0)));
            let q = self.mirror_at(c);
            let hit = s.closest(q);
            n += 1;
            if mesh::len(mesh::sub(s.pt(&hit), q)) < far {
                if let Some(&(j, _)) = self.tri_island.get(hit.tri).filter(|x| x.0 < self.islands.len()) {
                    *votes.entry(j).or_default() += 1;
                }
            }
        }
        let (&j, &v) = votes.iter().max_by_key(|x| (x.1, std::cmp::Reverse(x.0)))?;
        let r = self.islands[j].area3d / isl.area3d.max(1e-9);
        (j != i && v * 10 >= n * 6 && (0.5..2.0).contains(&r)).then_some(j)
    }

    /// The pieces given and, while the mirror is on, the ones on the other side.
    pub(super) fn with_twins(&self, ids: &[usize]) -> Vec<usize> {
        let mut out = ids.to_vec();
        for &i in ids {
            if let Some(j) = self.mirror_piece(i).filter(|j| !out.contains(j)) {
                out.push(j);
            }
        }
        out
    }

    /// While the mirror is on: give the pieces across from `ids` the mirrored grain direction.
    /// Returns how many pieces followed.
    pub(super) fn mirror_grain(&mut self, ids: &[usize]) -> usize {
        let mut done = 0;
        for &i in ids {
            let Some(j) = self.mirror_piece(i).filter(|j| !ids.contains(j)) else { continue };
            let isl = &self.islands[i];
            if isl.dir.is_none() {
                self.set_piece_dir(j, None);
                done += 1;
                continue;
            }
            let (on, set) = (isl.grain, isl.grain3.is_some());
            // the direction as it runs on the model, where it was drawn or in the middle
            let Some((lt, w)) = isl.spot(&self.mesh, isl.grain_at) else { continue };
            let t = isl.tris[lt];
            let at = (0..3).fold([0.0; 3], |s, k| mesh::add(s, mesh::scale(self.mesh.pos[self.mesh.tris[t][k]], w[k])));
            let Some(g) = self.islands[i].grain3.or_else(|| self.grain_dir(t)) else { continue };
            let (g, at) = (self.mirror_vec(g), self.mirror_at(at));
            let Some(d) = self.islands[j].angle_for_grain(&self.mesh, g, Some(at)) else { continue };
            let o = &mut self.islands[j];
            o.grain = on;
            (o.grain3, o.grain_at) = if set { (Some(g), Some(at)) } else { (None, None) };
            self.set_piece_dir_ex(j, Some(d));
            done += 1;
        }
        done
    }

    /// Turn the mirror on or off.
    pub(super) fn set_mirror(&mut self, on: bool) {
        self.sym_on = on;
        self.message = if on {
            format!("Mirror {} on: lines, fabrics and grain change on both sides", ["X", "Y", "Z"][self.sym_axis])
        } else {
            "Mirror off: changes stay on the side you work on".into()
        };
    }
}
