//! Build the `SpectraVoice` wavetable once, from the project harmonic map.
use super::{Controls, Result, random, unsupported};
use std::{collections::BTreeMap, f64::consts::TAU};

#[allow(
    clippy::arithmetic_side_effects,
    reason = "At most 16384 bins × a u16 frequency fits 32 bits. Harmonics ≤ 16, span 1–752, |offset| ≤ span, and 8-bit gains bound the fixed-point products."
)]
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
    let harmonics = centers
        .as_chunks::<2>()
        .0
        .iter()
        .zip(gain)
        .zip(widths)
        .zip(shapes);
    for (((word, &amplitude), &width), &shape) in harmonics {
        let mut level = i32::from(amplitude);
        if level == 0 {
            continue;
        }
        let count = match shape {
            1 => 1,
            14 => 16,
            _ => return Err(unsupported("unsupported SpectraVoice harmonic shape")),
        };
        let base = usize::from(u16::from_le_bytes(*word)) * n / 22050;
        for harmonic in 1..=count {
            let center = base * harmonic / 2;
            let width = usize::from(width) + 8 * (harmonic - 1);
            let span = ((width + 1) * n / 8192).max(1);
            let step = (128 << 14) / bin_number(span)?;
            let center_bin = bin_number(center)?;
            for (index, bin) in bins
                .iter_mut()
                .enumerate()
                .take((center + span + 1).min(n / 2))
                .skip(center.saturating_sub(span))
            {
                let offset = bin_number(index)? - center_bin;
                let x = (offset * step) >> 14;
                if !(-128..128).contains(&x) {
                    continue;
                }
                let shape_gain = if shape == 1 {
                    255
                } else {
                    let tri = 2 * (128 + x).min(127 - x);
                    let squared = (tri * tri) >> 8;
                    (squared * squared) >> 8
                };
                let gain = level * shape_gain / 256;
                let radians = f64::from(random(&mut rng) & 127);
                let (sin, cos) = radians.sin_cos();
                for (part, v) in bin.iter_mut().zip([cos, sin]) {
                    *part += ((v * 32767.).trunc() * f64::from(gain) / 256.).trunc();
                }
            }
            level = level * 4 / 5;
        }
    }
    // Legacy spectra reflect around the half-bin before the wrap point.
    let (low, high) = bins.split_at_mut(n / 2);
    for (dest, src) in high.iter_mut().rev().zip(low.iter()) {
        *dest = src.map(|v| -v);
    }
    *low.first_mut()
        .ok_or_else(|| unsupported("empty SpectraVoice spectrum"))? = [0.; 2];
    transform(&mut bins);
    let peak = bins.iter().map(|b| b[0].abs()).fold(0., f64::max);
    if peak == 0. {
        return Err(unsupported("empty SpectraVoice spectrum"));
    }
    Ok(bins
        .iter()
        .map(|v| crate::dsp::sample((v[0] / peak * 32768.).trunc().clamp(-32767., 32767.)) / 32768.)
        .collect())
}

fn bin_number(index: usize) -> Result<i32> {
    i32::try_from(index).map_err(|_| unsupported("invalid SpectraVoice bin"))
}

// Radix-2 decimation in frequency. The final permutation restores time order.
fn transform(values: &mut [[f64; 2]]) {
    let n = values.len();
    for bits in (1..=n.ilog2()).rev() {
        let size = 1 << bits;
        for block in values.chunks_exact_mut(size) {
            let (lo, hi) = block.split_at_mut(size / 2);
            for (i, (a, b)) in lo.iter_mut().zip(hi).enumerate() {
                #[allow(
                    clippy::as_conversions,
                    clippy::cast_precision_loss,
                    reason = "FFT indices and block sizes are at most 16384, exactly representable in f64."
                )]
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
        #[allow(
            clippy::arithmetic_side_effects,
            reason = "The transform length is a power of two between 2 and 16384, so its log is less than the word size."
        )]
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
        for (n, [real, imag]) in (0..).zip(data) {
            assert!((real - (TAU * f64::from(n) / 8.).cos()).abs() < 1e-12);
            assert!(imag.abs() < 1e-12);
        }
    }
}
