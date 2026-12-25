use sunvox_rs::Project;

#[test]
fn saved_and_automated_patch_volume_is_local_and_resets() {
    for (project, default) in [
        (include_bytes!("fixtures/fm.sunvox").as_slice(), 128i32),
        (include_bytes!("fixtures/kicker.sunvox").as_slice(), 256),
    ] {
        let mut changed = project.to_vec();
        let link = changed.windows(4).rposition(|b| b == b"SLNK").unwrap();
        let mut saved = b"CVAL\x04\x00\x00\x00".to_vec();
        saved.extend((default / 2).to_le_bytes());
        changed.splice(link..link, saved);
        // Restore original gain with a controller event on the second row.
        changed[72..80].copy_from_slice(&[0, 0, 2, 0, 0, 1, 0, 0]);
        changed[78..80].copy_from_slice(&u16::try_from(default * 128).unwrap().to_le_bytes());
        let mut automated = Project::load(&changed).unwrap().into_samples();
        let mut original = Project::load(project).unwrap().into_samples();
        let mut start = vec![];
        for i in 0..9000 {
            let pair = automated.next().unwrap();
            let expected = original
                .next()
                .unwrap()
                .map(|v| if i < 5760 { v * 0.5 } else { v });
            assert_eq!(pair, expected);
            start.push(pair);
        }
        automated.restart();
        assert!(automated.take(start.len()).eq(start));
        changed[77] = 255;
        assert!(Project::load(&changed).is_err());
    }
}
