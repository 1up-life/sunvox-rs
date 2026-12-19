//! Build the SpectraVoice wavetable once, from the project harmonic map.
use super::{Controls, Result, random, unsupported};
use std::{collections::BTreeMap, f64::consts::TAU};

pub(super) fn prepare(chunks: &BTreeMap<u32, Vec<u8>>, c: &Controls) -> Result<Vec<f32>> {
    if c[2] > 512 || c[3] > 512 || c[5] != 2 || c[7] > 2 {
        return Err(unsupported("unsupported SpectraVoice mode"));
    }
    let chunk = |id, len| {
        chunks
            .get(&id)
            .filter(|data| data.len() == len)
            .ok_or_else(|| unsupported("invalid SpectraVoice map"))
    };
    let centers = chunk(0, 32)?;
    let gain = chunk(1, 16)?;
    let widths = chunk(2, 16)?;
    let shapes = chunk(3, 16)?;
    let n = 4096usize << c[7];
    let mut bins = vec![[0.; 2]; n];
    let mut rng = 0;
    for (i, word) in centers.as_chunks::<2>().0.iter().enumerate() {
        let mut level = usize::from(gain[i]);
        if level == 0 {
            continue;
        }
        let shape = shapes[i];
        let count = match shape {
            1 => 1,
            14 => 16,
            _ => return Err(unsupported("unsupported SpectraVoice harmonic shape")),
        };
        let base = usize::from(u16::from_le_bytes(*word)) * n / 22050;
        for harmonic in 1..=count {
            let center = base * harmonic / 2;
            let width = usize::from(widths[i]) + 8 * (harmonic - 1);
            let span = ((width + 1) * n / 8192).max(1);
            for (index, bin) in bins
                .iter_mut()
                .enumerate()
                .take((center + span + 1).min(n / 2))
                .skip(center.saturating_sub(span))
            {
                let offset = index as i32 - center as i32;
                let x = (offset * ((128 << 14) / span as i32)) >> 14;
                if !(-128..128).contains(&x) {
                    continue;
                }
                let shape_gain = if shape == 1 {
                    255
                } else {
                    let tri = 2 * (128 + x).min(127 - x);
                    let squared = (tri * tri) >> 8;
                    ((squared * squared) >> 8) as usize
                };
                let gain = level * shape_gain / 256;
                let radians = f64::from(random(&mut rng) & 127);
                let (sin, cos) = radians.sin_cos();
                for (part, v) in bin.iter_mut().zip([cos, sin]) {
                    *part += ((v * 32767.).trunc() * gain as f64 / 256.).trunc();
                }
            }
            level = level * 4 / 5;
        }
    }
    // Legacy spectra reflect around the half-bin before the wrap point.
    for i in 0..n / 2 {
        bins[n - 1 - i] = bins[i].map(|v| -v);
    }
    bins[0] = [0.; 2];
    transform(&mut bins);
    let peak = bins.iter().map(|b| b[0].abs()).fold(0., f64::max);
    if peak == 0. {
        return Err(unsupported("empty SpectraVoice spectrum"));
    }
    Ok(bins
        .iter()
        .map(|v| (v[0] / peak * 32768.).trunc().clamp(-32767., 32767.) as f32 / 32768.)
        .collect())
}

// Radix-2 decimation in frequency. The final permutation restores time order.
fn transform(values: &mut [[f64; 2]]) {
    let n = values.len();
    for bits in (1..=n.ilog2()).rev() {
        let size = 1 << bits;
        for block in values.chunks_exact_mut(size) {
            let (lo, hi) = block.split_at_mut(size / 2);
            for (i, (a, b)) in lo.iter_mut().zip(hi).enumerate() {
                let (sin, cos) = (-TAU * i as f64 / size as f64).sin_cos();
                let x = a[0] - b[0];
                let y = a[1] - b[1];
                a[0] += b[0];
                a[1] += b[1];
                *b = [x * cos - y * sin, x * sin + y * cos];
            }
        }
    }
    for i in 0..n {
        let j = i.reverse_bits() >> (usize::BITS - n.ilog2());
        if j > i {
            values.swap(i, j);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opposite_bins_give_a_real_tone() {
        let mut data = [[0.; 2]; 8];
        data[1] = [0.5, 0.];
        data[7] = [0.5, 0.];
        transform(&mut data);
        for (n, [real, imag]) in data.into_iter().enumerate() {
            assert!((real - (TAU * n as f64 / 8.).cos()).abs() < 1e-12);
            assert!(imag.abs() < 1e-12);
        }
    }
}
