use tranxmit_sunvox::Project;
const FM: &[u8] = include_bytes!("../assets/fm.sunvox");
const KICK: &[u8] = include_bytes!("../assets/kicker.sunvox");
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
    for reference in include_bytes!("../assets/kicker.f32")
        .as_chunks::<8>()
        .0
        .iter()
        .skip(12000)
    {
        assert_eq!(Some(b_ref(*reference)), b.next());
        assert!(restarted.next().is_some());
    }
    assert_eq!(b.next(), None);
    let reference = include_bytes!("../assets/fm.f32");
    for (sample, bytes) in play().zip(reference.as_chunks::<8>().0) {
        assert_eq!(sample, b_ref(*bytes));
    }
}
fn b_ref(bytes: [u8; 8]) -> [f32; 2] {
    let [l0, l1, l2, l3, r0, r1, r2, r3] = bytes;
    [[l0, l1, l2, l3], [r0, r1, r2, r3]].map(f32::from_le_bytes)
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
fn high_pitch_advances_in_whole_stereo_frames_and_stops_at_sample_end() {
    let mut project = FM.to_vec();
    project[64] = 61;
    let mut output = Project::load(&project).unwrap().into_samples();
    let reference = include_bytes!("../assets/fm.f32").as_chunks::<8>().0;
    for &frame in reference.iter().step_by(2) {
        assert_eq!(output.next(), Some(b_ref(frame)));
    }
    assert_eq!(output.next(), Some([0.; 2]));
}

#[test]
fn fractional_pitch_keeps_the_phase_remainder_between_frames() {
    let mut project = KICK.to_vec();
    project[64] = 56;
    let mut output = Project::load(&project).unwrap().into_samples();
    let reference = include_bytes!("../assets/kicker.f32").as_chunks::<8>().0;
    // Seven semitones advance just under 1.5 source frames per output frame.
    for index in [0, 1, 2, 4, 5, 7, 8, 10] {
        assert_eq!(output.next(), Some(b_ref(reference[index])));
    }
}
