use sunvox_rs::Project;

const SONG: &[u8] = include_bytes!("../../examples/ganymede.sunvox");

#[test]
fn plays_the_full_score_at_both_rates() {
    for (rate, duration) in [(44100, 7_893_138), (48000, 8_591_154)] {
        let song = Project::at_rate(SONG, rate).unwrap();
        assert_eq!(song.title(), "2022-08-02 21-26");
        assert_eq!(song.lines(), 1408);
        assert_eq!(song.patterns(), (60, 141));
        assert_eq!(song.frames(), duration);
        let mut a = song.into_samples();
        let mut b = Project::at_rate(SONG, rate).unwrap().into_samples();
        for _ in 0..8192 {
            assert_eq!(a.next(), b.next());
        }
        drop(b);
        a.restart();
        let mut block = [[0.; 2]; 513];
        a.render(&mut block);
        assert!(block.iter().flatten().any(|v| v.abs() > 0.01));
        let first = block;
        a.restart();
        a.render(&mut block);
        assert_eq!(block, first);
        if rate == 44100 {
            let mut n = block.len();
            while n < duration {
                let got = a.render(&mut block);
                assert!(got > 0 && block[..got].iter().flatten().all(|v| v.is_finite()));
                n += got;
            }
            assert_eq!(n, duration);
            assert_eq!(a.next(), None);
        }
    }
}

#[test]
fn stereo_levels_and_first_differences_through_the_loop() {
    let mut player = Project::load(SONG).unwrap().stream(true);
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
            assert_eq!(player.render(&mut frames), frames.len());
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

#[test]
fn bad_links_samples_controllers_and_nested_projects_are_recoverable() {
    let field = |data: &[u8], tag: [u8; 4]| {
        data.windows(4)
            .position(|s| s == tag)
            .unwrap()
            .checked_add(8)
            .unwrap()
    };
    let link = field(SONG, *b"SLNK");
    let sample = field(SONG, *b"CHFF");
    let mapping = field(SONG, *b"CHFR");
    let first = field(SONG, *b"CVAL");
    let nested = SONG
        .windows(8)
        .skip(8)
        .position(|x| x == b"SVOX\0\0\0\0")
        .unwrap()
        + 8;
    let child_link = nested + field(&SONG[nested..], *b"SLNK");
    for (at, n) in [
        (link, 8),
        (link, 99),
        (link, 0),
        (sample, 1),
        (first, u32::MAX),
        (nested, 0),
        (child_link, 99),
    ] {
        let mut bad = SONG.to_vec();
        bad[at..at + 4].copy_from_slice(&n.to_le_bytes());
        assert!(Project::load(&bad).is_err(), "offset {at}");
    }
    for n in [link, mapping, first, sample, nested, SONG.len() - 1] {
        assert!(Project::load(&SONG[..n]).is_err());
    }
    assert!(Project::load(SONG).is_ok());
}
