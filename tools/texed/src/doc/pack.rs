//! Csempék elhelyezése egy atlaszban: polcos pakolás, magasság szerint csökkenő sorrendben.

/// Az elhelyezés eredménye: az atlasz mérete és csempénként a bal felső sarok (a bemenet sorrendjében).
#[derive(Debug, PartialEq)]
pub struct Packing {
    pub size: [u32; 2],
    pub positions: Vec<[u32; 2]>,
}

/// `sizes`: csempénként szélesség, magasság. Az atlasz szélessége kettő hatványa, kb. négyzetes.
pub fn pack(sizes: &[[u32; 2]]) -> Packing {
    let area: u64 = sizes.iter().map(|s| s[0] as u64 * s[1] as u64).sum();
    let widest = sizes.iter().map(|s| s[0]).max().unwrap_or(1);
    let width = ((area as f64).sqrt().ceil() as u32).max(widest).max(1).next_power_of_two();

    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(sizes[i][1]));

    let mut positions = vec![[0, 0]; sizes.len()];
    let (mut x, mut y, mut shelf) = (0, 0, 0);
    for i in order {
        let [w, h] = sizes[i];
        if x + w > width {
            (x, y, shelf) = (0, y + shelf, 0);
        }
        positions[i] = [x, y];
        x += w;
        shelf = shelf.max(h);
    }
    Packing { size: [width, (y + shelf).max(1)], positions }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_without_overlap() {
        let sizes = [[64, 64], [32, 32], [64, 64], [16, 16], [64, 64], [64, 64], [32, 32]];
        let p = pack(&sizes);
        assert!(p.size[0].is_power_of_two());
        for (i, (a, sa)) in p.positions.iter().zip(&sizes).enumerate() {
            assert!(a[0] + sa[0] <= p.size[0] && a[1] + sa[1] <= p.size[1]);
            for (b, sb) in p.positions.iter().zip(&sizes).skip(i + 1) {
                let apart = a[0] + sa[0] <= b[0] || b[0] + sb[0] <= a[0] || a[1] + sa[1] <= b[1] || b[1] + sb[1] <= a[1];
                assert!(apart, "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn empty_is_one_pixel() {
        assert_eq!(pack(&[]).size, [1, 1]);
    }
}
