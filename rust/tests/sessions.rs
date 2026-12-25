use sunvox_rs::Project;
const FM: &[u8] = include_bytes!("fixtures/fm.sunvox");
const KICK: &[u8] = include_bytes!("fixtures/kicker.sunvox");
#[test]
fn independent_sessions_match_the_native_reference() {
    let play = || Project::load(FM).unwrap().into_samples();
    let mut a = play();
    let mut b = Project::load(KICK).unwrap().into_samples();
    for _ in 0..12000 {
        a.next();
        b.next();
    }
    drop(a);
    let mut restarted = play();
    for reference in include_bytes!("fixtures/kicker.f32")
        .as_chunks::<8>()
        .0
        .iter()
        .skip(12000)
    {
        compare(b.next().unwrap(), reference, 1e-7);
    }
    assert_eq!(b.next(), None);
    let reference = include_bytes!("fixtures/fm.f32");
    for bytes in reference.as_chunks::<8>().0 {
        compare(restarted.next().unwrap(), bytes, 0.00025);
    }
    assert!(restarted.next().is_none());
}
// The native reference was compiled with fast math. Compare the real synth
// output with a per-sample bound, including both ends of each envelope.
fn compare(frame: [f32; 2], bytes: &[u8], tolerance: f32) {
    for (sample, raw) in frame.into_iter().zip(bytes.as_chunks::<4>().0) {
        assert!((sample - f32::from_le_bytes(*raw)).abs() < tolerance);
    }
}
#[test]
fn bounded_and_recoverable() {
    for n in 0..FM.len() {
        assert!(Project::load(&FM[..n]).is_err());
    }
    assert!(Project::load(&vec![0; 65537]).is_err());
    let mut bad = FM.to_vec();
    bad[12..16].fill(255);
    assert!(Project::load(&bad).is_err());
    assert_eq!(Project::load(FM).unwrap().frames(), 32 * 5760);
}

#[test]
fn explicit_loop_continues_past_the_last_row() {
    let project = Project::load(FM).unwrap();
    let length = project.frames();
    let mut frames = project.stream(true).skip(length);
    assert!(frames.by_ref().take(4800).any(|[l, _]| l.abs() > 0.01));
}

#[test]
fn sub_block_loop_has_no_silent_padding() {
    let mut one_line = FM.to_vec();
    one_line[28..32].copy_from_slice(&512u32.to_le_bytes()); // BPM
    one_line[40..44].copy_from_slice(&1u32.to_le_bytes()); // speed
    one_line[60..64].copy_from_slice(&8u32.to_le_bytes()); // PDTA
    one_line[340..344].copy_from_slice(&1u32.to_le_bytes()); // PLIN
    one_line.drain(72..320);
    let project = Project::load(&one_line).unwrap();
    let length = project.frames();
    assert!((1..512).contains(&length));
    let mut pcm = project.stream(true).skip(length);
    assert!(pcm.by_ref().take(length).any(|[l, _]| l.abs() > 0.0001));
}

#[test]
fn clock_and_pitch_are_per_project_and_outputs_stop_at_the_valid_prefix() {
    let mut tune = FM.to_vec();
    tune[64] += 12;
    let mut original = Project::at_rate(FM, 44100).unwrap().into_samples();
    let mut higher = Project::at_rate(&tune, 44100).unwrap().into_samples();
    let mut a = [[0.; 2]; 2048];
    let mut b = a;
    assert_eq!(original.render(&mut a), a.len());
    higher.render(&mut b);
    assert_ne!(a, b);
    original.restart();
    assert_eq!(original.render(&mut b), b.len());
    assert_eq!(a, b);
    let mut tail = [[3.; 2]; 23];
    let mut last = original.skip(169_344 - a.len() - 11);
    for target in &mut tail[..11] {
        *target = last.next().unwrap();
    }
    assert!(last.next().is_none());
    assert!(Project::at_rate(FM, 0).is_err());
}

#[test]
fn short_blocks_leave_sentinels_and_unsupported_graphs_fail_closed() {
    let project = Project::load(KICK).unwrap();
    let frames = project.frames();
    let mut pcm = project.into_samples();
    let mut output = vec![[5.; 2]; frames + 8];
    assert_eq!(pcm.render(&mut output), frames);
    assert_eq!(&output[frames..], &[[5.; 2]; 8]);
    assert_eq!(pcm.render(&mut output), 0);
    let mut invalid = KICK.to_vec();
    invalid[68] = 1;
    assert!(Project::load(&invalid).is_err());
    let mut unsupported = FM.to_vec();
    let at = unsupported.windows(4).position(|w| w == b"STYP").unwrap() + 8;
    unsupported[at] = b'X';
    assert!(Project::load(&unsupported).is_err());
}

#[test]
fn fractional_tempo_keeps_subframe_tick_precision() {
    let mut tune = KICK.to_vec();
    tune[28..32].copy_from_slice(&118u32.to_le_bytes());
    for rate in [44100, 48000] {
        let expected = (u64::from(rate) * 60 * 256 / 118 / 24) * 6 * 32 / 256;
        let project = Project::at_rate(&tune, rate).unwrap();
        assert_eq!(project.frames(), usize::try_from(expected).unwrap());
        assert_eq!(
            project.into_samples().count(),
            usize::try_from(expected).unwrap()
        );
    }
}

#[test]
fn the_first_kick_is_synthesized_at_the_requested_velocity() {
    let mut tune = KICK.to_vec();
    tune[65] = 65;
    let half = Project::load(&tune).unwrap().into_samples();
    let original = Project::load(KICK).unwrap().into_samples();
    for (quiet, full) in half.zip(original).take(12000) {
        assert_eq!(quiet, full.map(|x| x * 0.5));
    }
}
