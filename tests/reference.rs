#![cfg(not(target_family = "wasm"))]

use sunvox_rs::Player;

#[test]
fn live_playback_matches_sunvox_and_loops() {
    let project = include_bytes!("../examples/ganymede.sunvox");
    // SAFETY: the example is an unmodified, known-good project.
    let open = |rate| unsafe { Player::from_bytes(project, rate) };

    {
        let mut player = open(44_100).unwrap();
        assert_eq!(player.length_frames(), 7_893_138);
        assert!(open(48_000).is_err());
        player.render(&mut []);
        let mut frames = vec![[f32::NAN; 2]; 2051];
        player.render(&mut frames);
        assert!(frames.iter().flatten().all(|s| s.is_finite()));
        assert!(frames.iter().flatten().any(|s| s.abs() > 0.1));
    }

    let mut player = open(48_000).unwrap();
    assert_eq!(player.length_frames(), 8_591_154);

    // One-second windows from stock SunVox 2.1.4d, including the first
    // second after restart. Noise varies between plays, so check levels
    // and first differences (sensitive to high frequencies) per channel.
    let windows = [
        (1, [0.25528, 0.25527], [0.02427, 0.02398]),
        (3, [0.11515, 0.11284], [0.01733, 0.01586]),
        (31, [0.26084, 0.24923], [0.01814, 0.01669]),
        (91, [0.25377, 0.25136], [0.02530, 0.02425]),
        (136, [0.25293, 0.25640], [0.02606, 0.02552]),
        (166, [0.11052, 0.10592], [0.01739, 0.01592]),
        (180, [0.24200, 0.24139], [0.02487, 0.02389]),
    ];
    let mut frames = vec![[0.0; 2]; 48_000];
    let mut elapsed = 0;
    for (end, level, delta) in windows {
        while elapsed < end {
            player.render(&mut frames);
            assert!(frames.iter().flatten().all(|s| s.is_finite()));
            elapsed += 1;
        }
        // The opening second is nearly mono (stock peak difference 0.00783).
        assert!(frames.iter().any(|[l, r]| (l - r).abs() > 0.005));
        for ch in 0..2 {
            let energy: f32 = frames.iter().map(|frame| frame[ch].powi(2)).sum();
            let changes: f32 = frames
                .windows(2)
                .map(|w| (w[1][ch] - w[0][ch]).powi(2))
                .sum();
            let rms = (energy / 48_000.0).sqrt();
            let slope = (changes / 47_999.0).sqrt();
            assert!(
                (rms - level[ch]).abs() < 0.015,
                "second {end}, channel {ch}, RMS {rms}"
            );
            assert!(
                (slope - delta[ch]).abs() < 0.003,
                "second {end}, channel {ch}, difference RMS {slope}"
            );
        }
    }
}
