//! Visszavonás: a teljes szerkeszthető tartalom pillanatképei. A textúrák kicsik (néhány tucat
//! alakzat), így ez egyszerűbb és biztosabb, mint műveletenként visszafelé számolni.

use super::project::Content;

const LIMIT: usize = 200;

#[derive(Default)]
pub struct History {
    undo: Vec<Content>,
    redo: Vec<Content>,
}

impl History {
    /// A módosítás *előtti* állapot. Ha nem változott semmi azóta, nem kerül be még egyszer.
    pub fn push(&mut self, before: &Content) {
        if self.undo.last() != Some(before) {
            self.undo.push(before.clone());
            if self.undo.len() > LIMIT {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
    }

    pub fn undo(&mut self, current: &mut Content) -> bool {
        Self::step(&mut self.undo, &mut self.redo, current)
    }

    pub fn redo(&mut self, current: &mut Content) -> bool {
        Self::step(&mut self.redo, &mut self.undo, current)
    }

    fn step(from: &mut Vec<Content>, to: &mut Vec<Content>, current: &mut Content) -> bool {
        // Az azonos állapotokat (pl. egy változás nélküli húzás) átugorja.
        while let Some(state) = from.pop() {
            if state != *current {
                to.push(std::mem::replace(current, state));
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::project::Block;

    fn content(n: usize) -> Content {
        Content { textures: vec![], blocks: (0..n).map(|i| Block { name: i.to_string(), sides: Default::default(), liquid: false, transparent: false }).collect(), entities: vec![] }
    }

    #[test]
    fn undo_redo() {
        let mut h = History::default();
        let mut c = content(0);
        h.push(&c);
        c = content(1);
        h.push(&c);
        c = content(2);
        assert!(h.undo(&mut c));
        assert_eq!(c, content(1));
        assert!(h.undo(&mut c));
        assert_eq!(c, content(0));
        assert!(!h.undo(&mut c));
        assert!(h.redo(&mut c));
        assert_eq!(c, content(1));
    }
}
