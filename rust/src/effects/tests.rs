use super::{Effect, Stereo};

fn effect(name: &str, values: &[i32]) -> Effect {
    Effect::from_controls(name, values, 48000, 118).unwrap()
}

#[test]
fn eight_line_echo_has_a_half_delay_right_tap_and_full_delay_feedback() {
    for rate in [44100, 48000, 96000] {
        let tick = rate * 60 * 256 / 118 / 24;
        let delay = tick * 6 * 8 / 256;
        let mut e =
            Effect::from_controls("Echo", &[208, 20, 128, 8, 1, 4, 16384, 0, 2000], rate, 118)
                .unwrap();
        assert_eq!(e.frame([1.; 2]), [208. / 256.; 2]);
        for frame in 1..=delay * 2 {
            let [left, right] = e.frame([0.; 2]);
            let gain = |offset| {
                if frame == offset {
                    20. / 256.
                } else if frame == offset + delay {
                    10. / 256.
                } else {
                    0.
                }
            };
            assert_eq!([left, right], [gain(delay), gain(delay / 2)]);
        }
    }
}

#[test]
fn automation_and_restarts_are_local_to_one_voice() {
    let mut a = effect("Echo", &[]);
    let mut b = effect("Echo", &[]);
    a.control(0, 16384);
    a.control(usize::MAX, u16::MAX);
    assert_eq!(a.frame([1.; 2]), [0.5; 2]);
    assert_eq!(b.frame([0.; 2]), [0.; 2]);
    a.reset();
    for _ in 0..48001 {
        assert_eq!(a.frame([0.; 2]), [0.; 2]);
    }
    assert_eq!(a.frame([1.; 2]), [1.; 2]);
}

#[test]
fn unity_eq_reconstructs_both_channels_with_three_frames_of_latency() {
    let mut eq = effect("EQ", &[]);
    for i in 0..500 {
        let v = [0.25, -0.75];
        let output = eq.frame(if i == 0 { v } else { [0.; 2] });
        let expected = if i == 3 { v } else { [0.; 2] };
        for ch in 0..2 {
            assert!((output[ch] - expected[ch]).abs() < 1e-6);
        }
    }
}

#[test]
fn filter_selects_low_or_high_frequencies_and_blends_the_dry_path() {
    let mut lp = effect("Filter", &[256, 1953, 0, 0, 8, 0, 0, 256]);
    let mut hp = effect("Filter", &[256, 1536, 1000, 1, 256, 0, 0, 256]);
    for _ in 0..1000 {
        lp.frame([1., 0.]);
        hp.frame([1., 0.]);
    }
    assert!((lp.frame([1., 0.])[0] - 1.).abs() < 1e-5);
    assert!(hp.frame([1., 0.])[0].abs() < 1e-5);
    lp.control(7, 0);
    assert_eq!(lp.frame([-0.25, 0.5]), [-0.25, 0.5]);
}

#[test]
fn compressor_delays_both_channels_by_one_ms_and_limits_with_one_gain() {
    let mut comp = effect("Compressor", &[256, 256, 100, 1, 300, 0, 0]);
    for _ in 0..48 {
        assert_eq!(comp.frame([2., -1.]), [0.; 2]);
    }
    for _ in 0..2000 {
        comp.frame([2., -1.]);
    }
    let [left, right] = comp.frame([2., -1.]);
    assert!((left - 1.).abs() < 1e-5);
    assert_eq!(right, -left * 0.5);
}

#[test]
fn clap_distortion_routes_opposite_signals_and_responds_to_power() {
    let mut d = effect("Distortion", &[128, 0, 256, 16, 44100, 0]);
    let max = 32767. / 32768.;
    assert_eq!(d.frame([0.1, -0.2]), [max, -max]);
    d.control(2, 0);
    assert_eq!(d.frame([0.1, -0.2]), [0.1, -0.2]);
}

#[test]
fn vibrato_preserves_dc_and_changes_delay_with_depth() {
    let mut vib = effect("Vibrato", &[256, 2, 146, 0, 0, 0, 0]);
    let dc = [0.25, 0.5];
    assert_eq!(vib.frame(dc), [0.; 2]);
    for _ in 0..4000 {
        vib.frame(dc);
    }
    assert_eq!(vib.frame(dc), dc);
    vib.control(1, 0);
    assert_eq!(vib.frame([1., 0.]), [1., 0.]);
}

#[test]
fn pad_reverb_has_a_stereo_tail_and_reproducible_reset() {
    let mut room = effect("Reverb", &[191, 65, 170, 100, 256, 0, 0, 1, 49, 0]);
    let impulse = |room: &mut Effect| -> Vec<Stereo> {
        (0..20000)
            .map(|i| room.frame(if i == 0 { [1.; 2] } else { [0.; 2] }))
            .collect()
    };
    let output = impulse(&mut room);
    assert_eq!(output[0], [191. / 256.; 2]);
    assert!(
        output[1..]
            .iter()
            .any(|pair| (pair[0] - pair[1]).abs() > 0.)
    );
    assert!(output[15000..].iter().flatten().any(|x| x.abs() > 1e-5));
    room.reset();
    assert_eq!(output, impulse(&mut room));
}

#[test]
fn invalid_controls_fail_without_allocating_unbounded_delays() {
    for (name, values) in [
        ("Echo", vec![0, 0, 0, i32::MAX]),
        ("Filter", vec![-1]),
        ("Reverb", vec![0; 11]),
        ("Compressor", vec![256, 256, 100, 1, 300, 0, 1]),
        ("Unknown", vec![]),
    ] {
        assert!(Effect::from_controls(name, &values, 48000, 118).is_err());
    }
    assert!(Effect::from_controls("Echo", &[], 0, 118).is_err());
    assert!(Effect::from_controls("Echo", &[], 48000, 0).is_err());
}

#[test]
fn extreme_automation_stays_finite_and_reset_restores_the_saved_state() {
    for kind in [
        "Filter",
        "Echo",
        "EQ",
        "Reverb",
        "Compressor",
        "Vibrato",
        "Distortion",
    ] {
        let mut processor = Effect::from_controls(kind, &[], 192_000, 32).unwrap();
        let first = processor.frame([1., -1.]);
        for value in [u16::MAX, 0, 16384, 32768] {
            for i in 0..=15 {
                processor.control(i, value);
                for j in 0..250 {
                    let wave = if j % 2 == 0 { 0.25 } else { -0.5 };
                    assert!(
                        processor.frame([wave, -wave]).iter().all(|v| v.is_finite()),
                        "{kind} control {i}"
                    );
                }
            }
        }
        processor.reset();
        assert_eq!(processor.frame([1., -1.]), first);
    }
}

#[test]
fn bit_reduction_truncates_before_discarding_low_bits() {
    let mut distortion = effect("Distortion", &[128, 0, 0, 14, 44100, 0]);
    let unit = 1. / 32768.;
    // At 14 bits the grid is four Q15 units. A signed shift rounds down,
    // whereas conversion to the initial Q15 integer rounds toward zero.
    assert_eq!(
        distortion.frame([3.75 * unit, -4.75 * unit]),
        [0., -4. * unit]
    );
    assert_eq!(
        distortion.frame([4.75 * unit, -3.75 * unit]),
        [4. * unit, -4. * unit]
    );
}
