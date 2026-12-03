//! A kijelölt alakzatok a szerkesztett textúrában. Több is lehet (Ctrl/Shift + kattintás, keretes
//! kijelölés); az utoljára kijelölt az „elsődleges”: azt mutatja a tulajdonságpanel, és azon
//! dolgozik a csomópont-szerkesztés.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    /// Kijelölési sorrendben; az utolsó az elsődleges.
    items: Vec<usize>,
}

impl Selection {
    pub fn primary(&self) -> Option<usize> {
        self.items.last().copied()
    }

    pub fn contains(&self, i: usize) -> bool {
        self.items.contains(&i)
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Növekvő sorrendben (alulról felfelé a rétegekben).
    pub fn sorted(&self) -> Vec<usize> {
        let mut v = self.items.clone();
        v.sort_unstable();
        v
    }

    /// Csak ez legyen kijelölve (`None`: semmi).
    pub fn set(&mut self, i: Option<usize>) {
        self.items.clear();
        self.items.extend(i);
    }

    /// Több elem, az utolsó lesz az elsődleges.
    pub fn set_many(&mut self, items: impl IntoIterator<Item = usize>) {
        self.items.clear();
        for i in items {
            self.add(i);
        }
    }

    /// Hozzáadás (elsődleges lesz).
    pub fn add(&mut self, i: usize) {
        self.items.retain(|&x| x != i);
        self.items.push(i);
    }

    /// Ki-be (Ctrl/Shift + kattintás).
    pub fn toggle(&mut self, i: usize) {
        if self.contains(i) {
            self.items.retain(|&x| x != i);
        } else {
            self.items.push(i);
        }
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// Az `n`-nél nem kisebb indexek eldobása (pl. visszavonás után kevesebb alakzat lett).
    pub fn clamp(&mut self, n: usize) {
        self.items.retain(|&i| i < n);
    }

    /// Indexek átírása (pl. rétegsorrend változásakor): `map[régi] = új`.
    pub fn remap(&mut self, map: &[usize]) {
        for i in &mut self.items {
            *i = map[*i];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_and_primary() {
        let mut s = Selection::default();
        s.set(Some(3));
        s.toggle(1);
        assert_eq!(s.primary(), Some(1));
        assert_eq!(s.sorted(), vec![1, 3]);
        s.toggle(1);
        assert_eq!(s.primary(), Some(3));
        s.add(3);
        assert_eq!(s.len(), 1);
        s.set_many([5, 2, 7]);
        s.clamp(6);
        assert_eq!(s.sorted(), vec![2, 5]);
        assert_eq!(s.primary(), Some(2));
    }
}
