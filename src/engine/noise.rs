//! Zaj: determinisztikus, magfüggő gradiens-zaj (Perlin-típusú) 2D-ben és 3D-ben, fraktális összegek
//! (fBm, hegyes „ridged”) és olcsó hash-függvények. A világgenerálás alapja: ugyanaz a mag és koordináta
//! mindig ugyanazt adja, bármelyik szálon, bármilyen sorrendben (a chunkok párhuzamosan generálódnak).
//!
//! ```ignore
//! let noise = Noise::new(1234);
//! let height = 40.0 + 20.0 * noise.fbm2(x * 0.004, z * 0.004, 5);    // -1..1 körüli fBm
//! let cave = noise.perlin3(x * 0.05, y * 0.05, z * 0.05).abs() < 0.07;
//! ```

/// Egész koordináták hash-e (szétszórt, determinisztikus).
pub fn hash2(x: i32, z: i32, seed: u32) -> u32 {
    let mut h = seed.wrapping_add((x as u32).wrapping_mul(0x9e37_79b1)).wrapping_add((z as u32).wrapping_mul(0x85eb_ca6b));
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    h ^= h >> 15;
    h
}

pub fn hash3(x: i32, y: i32, z: i32, seed: u32) -> u32 {
    hash2(x.wrapping_add((y as u32).wrapping_mul(0x27d4_eb2f) as i32), z, seed ^ (y as u32).wrapping_mul(0x1656_67b1))
}

/// A hash 0..1 közti lebegőpontos értékként.
pub fn unit(h: u32) -> f32 {
    (h >> 8) as f32 / (1u32 << 24) as f32
}

#[derive(Clone, Debug)]
pub struct Noise {
    seed: u32,
    perm: [u8; 512],
}

fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

impl Noise {
    pub fn new(seed: u32) -> Self {
        // A permutáció a maggal kevert (Fisher-Yates, hash-ből húzva).
        let mut p: Vec<u8> = (0..=255).collect();
        for i in (1..256).rev() {
            let j = (hash2(i as i32, 0, seed) % (i as u32 + 1)) as usize;
            p.swap(i, j);
        }
        let mut perm = [0u8; 512];
        for i in 0..512 {
            perm[i] = p[i & 255];
        }
        Self { seed, perm }
    }

    pub fn seed(&self) -> u32 {
        self.seed
    }

    fn grad2(h: u8, x: f32, z: f32) -> f32 {
        // 8 irány.
        match h & 7 {
            0 => x + z,
            1 => x - z,
            2 => -x + z,
            3 => -x - z,
            4 => x,
            5 => -x,
            6 => z,
            _ => -z,
        }
    }

    /// 2D gradiens-zaj, kb. -1..1.
    pub fn perlin2(&self, x: f32, z: f32) -> f32 {
        let (xi, zi) = (x.floor(), z.floor());
        let (xf, zf) = (x - xi, z - zi);
        let (xi, zi) = ((xi as i32 & 255) as usize, (zi as i32 & 255) as usize);
        let p = &self.perm;
        let (aa, ab, ba, bb) = (p[p[xi] as usize + zi], p[p[xi] as usize + zi + 1], p[p[xi + 1] as usize + zi], p[p[xi + 1] as usize + zi + 1]);
        let (u, v) = (fade(xf), fade(zf));
        let x1 = lerp(Self::grad2(aa, xf, zf), Self::grad2(ba, xf - 1.0, zf), u);
        let x2 = lerp(Self::grad2(ab, xf, zf - 1.0), Self::grad2(bb, xf - 1.0, zf - 1.0), u);
        lerp(x1, x2, v) * 0.7071
    }

    fn grad3(h: u8, x: f32, y: f32, z: f32) -> f32 {
        // 12 él-irány.
        match h % 12 {
            0 => x + y,
            1 => -x + y,
            2 => x - y,
            3 => -x - y,
            4 => x + z,
            5 => -x + z,
            6 => x - z,
            7 => -x - z,
            8 => y + z,
            9 => -y + z,
            10 => y - z,
            _ => -y - z,
        }
    }

    /// 3D gradiens-zaj, kb. -1..1 (barlangokhoz, lebegő szigetekhez).
    pub fn perlin3(&self, x: f32, y: f32, z: f32) -> f32 {
        let (xf0, yf0, zf0) = (x.floor(), y.floor(), z.floor());
        let (xf, yf, zf) = (x - xf0, y - yf0, z - zf0);
        let (xi, yi, zi) = ((xf0 as i32 & 255) as usize, (yf0 as i32 & 255) as usize, (zf0 as i32 & 255) as usize);
        let p = &self.perm;
        let a = p[xi] as usize + yi;
        let (aa, ab) = (p[a] as usize + zi, p[a + 1] as usize + zi);
        let b = p[xi + 1] as usize + yi;
        let (ba, bb) = (p[b] as usize + zi, p[b + 1] as usize + zi);
        let (u, v, w) = (fade(xf), fade(yf), fade(zf));
        let g = |h: usize, dx: f32, dy: f32, dz: f32| Self::grad3(p[h], xf - dx, yf - dy, zf - dz);
        let x1 = lerp(g(aa, 0.0, 0.0, 0.0), g(ba, 1.0, 0.0, 0.0), u);
        let x2 = lerp(g(ab, 0.0, 1.0, 0.0), g(bb, 1.0, 1.0, 0.0), u);
        let y1 = lerp(x1, x2, v);
        let x3 = lerp(g(aa + 1, 0.0, 0.0, 1.0), g(ba + 1, 1.0, 0.0, 1.0), u);
        let x4 = lerp(g(ab + 1, 0.0, 1.0, 1.0), g(bb + 1, 1.0, 1.0, 1.0), u);
        let y2 = lerp(x3, x4, v);
        lerp(y1, y2, w) * 0.9
    }

    /// Fraktális Brown-mozgás: `octaves` db perlin2 összege, oktávonként kétszeres frekvenciával és
    /// félakkora amplitúdóval; -1..1-re normálva.
    pub fn fbm2(&self, x: f32, z: f32, octaves: u32) -> f32 {
        let (mut sum, mut amp, mut freq, mut norm) = (0.0, 1.0, 1.0, 0.0);
        for i in 0..octaves {
            // Oktávonként eltolt minta, hogy ne essenek egybe a rácsvonalak.
            sum += amp * self.perlin2(x * freq + i as f32 * 17.3, z * freq - i as f32 * 9.1);
            norm += amp;
            amp *= 0.5;
            freq *= 2.0;
        }
        sum / norm
    }

    pub fn fbm3(&self, x: f32, y: f32, z: f32, octaves: u32) -> f32 {
        let (mut sum, mut amp, mut freq, mut norm) = (0.0, 1.0, 1.0, 0.0);
        for i in 0..octaves {
            sum += amp * self.perlin3(x * freq + i as f32 * 13.7, y * freq, z * freq - i as f32 * 5.9);
            norm += amp;
            amp *= 0.5;
            freq *= 2.0;
        }
        sum / norm
    }

    /// Hegyes (ridged) fraktál: éles gerincek, 0..1 (hegységekhez).
    pub fn ridged2(&self, x: f32, z: f32, octaves: u32) -> f32 {
        let (mut sum, mut amp, mut freq, mut norm) = (0.0, 1.0, 1.0, 0.0);
        let mut weight = 1.0f32;
        for i in 0..octaves {
            let n = 1.0 - self.perlin2(x * freq + i as f32 * 31.7, z * freq + i as f32 * 7.3).abs();
            let n = n * n * weight;
            weight = (n * 1.6).clamp(0.0, 1.0);
            sum += amp * n;
            norm += amp;
            amp *= 0.5;
            freq *= 2.0;
        }
        sum / norm
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_and_seed_dependent() {
        let (a, b) = (Noise::new(1), Noise::new(1));
        assert_eq!(a.perlin2(3.7, -9.2), b.perlin2(3.7, -9.2));
        assert_eq!(a.perlin3(1.1, 2.2, 3.3), b.perlin3(1.1, 2.2, 3.3));
        assert_ne!(Noise::new(2).perlin2(3.7, -9.2), a.perlin2(3.7, -9.2));
    }

    #[test]
    fn range_is_bounded_and_centered() {
        let n = Noise::new(7);
        let (mut lo, mut hi, mut sum, mut count) = (f32::MAX, f32::MIN, 0.0, 0);
        for i in 0..200 {
            for j in 0..200 {
                let v = n.fbm2(i as f32 * 0.137, j as f32 * 0.171, 4);
                lo = lo.min(v);
                hi = hi.max(v);
                sum += v;
                count += 1;
            }
        }
        assert!(lo >= -1.05 && hi <= 1.05, "{lo} {hi}");
        assert!(hi - lo > 0.7, "van változatosság: {lo}..{hi}");
        assert!((sum / count as f32).abs() < 0.1, "nulla körüli átlag");
        let r = n.ridged2(1.3, 2.4, 4);
        assert!((0.0..=1.05).contains(&r));
    }

    #[test]
    fn is_continuous() {
        let n = Noise::new(3);
        let mut worst = 0.0f32;
        for i in 0..500 {
            let x = i as f32 * 0.05;
            worst = worst.max((n.perlin2(x, 1.0) - n.perlin2(x + 0.01, 1.0)).abs());
            worst = worst.max((n.perlin3(x, 1.0, 2.0) - n.perlin3(x + 0.01, 1.0, 2.0)).abs());
        }
        assert!(worst < 0.06, "{worst}");
    }

    #[test]
    fn hashes_are_spread_and_unit_is_in_range() {
        let mut buckets = [0u32; 8];
        for x in 0..80 {
            for z in 0..80 {
                buckets[(unit(hash2(x, z, 5)) * 8.0) as usize] += 1;
            }
        }
        assert!(buckets.iter().all(|&b| b > 600 && b < 1000), "{buckets:?}");
        assert_ne!(hash3(1, 2, 3, 0), hash3(3, 2, 1, 0));
    }
}
