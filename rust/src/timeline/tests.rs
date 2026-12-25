use super::*;

fn field(tag: [u8; 4], data: &[u8]) -> Block<'_> {
    Block { tag, data }
}

const NOTE: Cell = [49, 129, 2, 0, 0, 0, 0, 0];

fn pattern<'a>(data: &'a [Cell], lines: &'a [u8; 4]) -> Vec<Block<'a>> {
    vec![
        field(*b"PDTA", data.as_flattened()),
        field(*b"PCHN", &[1, 0, 0, 0]),
        field(*b"PLIN", lines),
    ]
}

fn run(patterns: &[Vec<Block<'_>>]) -> Result<Timeline> {
    compile(patterns, 125, 6, 48_000, true, &[true, true, false])
}

#[test]
fn negative_origin_skips_cells_but_keeps_the_clone_source() {
    let cells = [NOTE, [128, 0, 0, 0, 0, 0, 0, 0]];
    let mut first = pattern(&cells, &[2, 0, 0, 0]);
    first.push(field(*b"PXXX", &[255; 4]));
    let copy = vec![
        field(*b"PPAR", &[1, 0, 0, 0]),
        field(*b"PXXX", &[1, 0, 0, 0]),
    ];
    let song = run(&[vec![], first, copy]).unwrap();
    assert_eq!((song.lines, song.originals, song.clones), (3, 1, 1));
    assert_eq!(song.frames, 17280);
    assert_eq!(song.events.len(), 2);
    assert_eq!(song.events[0].frame, 5760);
    assert_eq!(song.events[1].kind, Kind::Off);
}

#[test]
fn a_tie_preserves_the_voice_and_portamento_does_not_retrigger() {
    let mut prior = pattern(&[NOTE], &[1, 0, 0, 0]);
    prior.push(field(*b"PFLG", &[2, 0, 0, 0]));
    prior.push(field(*b"PYYY", &[252, 255, 255, 255]));
    let sequence = [
        [51, 0, 2, 0, 3, 0, 32, 0],
        [0, 0, 0, 0, 4, 0, 8, 16],
        [0, 65, 0, 0, 0, 0, 0, 0],
    ];
    let mut next = pattern(&sequence, &[3, 0, 0, 0]);
    next.push(field(*b"PXXX", &[1, 0, 0, 0]));
    let song = run(&[prior, next]).unwrap();
    let events = song.events;
    assert_eq!(events[1].kind, Kind::Pitch(49.5));
    assert_eq!(events[4].kind, Kind::Pitch(51.));
    assert!(matches!(events[6].kind, Kind::Pitch(_)));
    assert_ne!(events[6].kind, Kind::Pitch(51.));
    assert_eq!(events[11].kind, Kind::Pitch(51.));
    assert_eq!(events[12].kind, Kind::Velocity(65));
    assert!(events.iter().all(|e| e.lane == 0 && e.module == 1));
}

#[test]
fn delay_sorts_after_controls_and_same_row_tempo_applies_to_every_lane() {
    let cells = [
        [49, 129, 2, 0, 0x1d, 0, 2, 0],
        [0, 0, 2, 0, 0x0f, 29, 3, 0],
        [128, 0, 0, 0, 0, 0, 0, 0],
        [0, 0, 0, 0, 0x1f, 0, 250, 0],
    ];
    let mut two = pattern(&cells, &[2, 0, 0, 0]);
    two[1] = field(*b"PCHN", &[2, 0, 0, 0]);
    let song = run(&[two]).unwrap();
    assert_eq!(song.frames, 4320);
    assert_eq!(
        song.events[0].kind,
        Kind::Control {
            index: 28,
            value: 3
        }
    );
    assert_eq!(song.events[1].frame, 1920);
    assert_eq!(song.events[2].frame, 2880);
    assert_eq!(song.events[2].kind, Kind::Off);
}

#[test]
fn releases_precede_retriggers_at_the_same_boundary() {
    let p = pattern(&[NOTE], &[1, 0, 0, 0]);
    let mut second = p.clone();
    second.push(field(*b"PXXX", &[1, 0, 0, 0]));
    let song = run(&[second, p]).unwrap();
    assert_eq!(song.events[1].frame, song.events[2].frame);
    assert_eq!(song.events[1].kind, Kind::Off);
    assert!(matches!(song.events[2].kind, Kind::Note { .. }));
}

#[test]
fn reject_bad_references_cells_overlap_and_runaway_timelines() {
    let p = pattern(&[NOTE], &[1, 0, 0, 0]);
    assert!(run(&[p.clone(), p.clone()]).is_err());
    assert!(run(&[vec![field(*b"PPAR", &[0; 4])]]).is_err());
    assert!(
        run(&[
            vec![field(*b"PPAR", &[1, 0, 0, 0])],
            vec![field(*b"PPAR", &[0; 4])]
        ])
        .is_err()
    );
    assert!(run(&[pattern(&[NOTE], &[2, 0, 0, 0])]).is_err());
    for i in [0, 1, 2, 3, 4] {
        let mut bad = NOTE;
        bad[i] = 255;
        assert!(run(&[pattern(&[bad], &[1, 0, 0, 0])]).is_err());
    }
    let mut late = p.clone();
    late.push(field(*b"PXXX", &[255, 255, 255, 127]));
    assert!(run(&[late]).is_err());
    let mut hole = NOTE;
    hole[2] = 3;
    assert!(run(&[pattern(&[hole], &[1, 0, 0, 0])]).is_err());
    assert_eq!(run(&[p]).unwrap().frames, 5760);
}

#[test]
fn clipping_a_multichannel_pattern_keeps_lane_and_row_order() {
    let note = |key| [key, 129, 2, 0, 0, 0, 0, 0];
    let cells = [note(40), note(41), note(42), note(43), note(44), note(45)];
    let mut group = pattern(&cells, &[3, 0, 0, 0]);
    group[1] = field(*b"PCHN", &[2, 0, 0, 0]);
    group.push(field(*b"PXXX", &[255; 4]));
    let timeline = run(&[group]).unwrap();
    assert_eq!(timeline.lines, 2);
    let events: Vec<_> = timeline
        .events
        .iter()
        .map(|e| (e.frame, e.lane, e.kind))
        .collect();
    let on = |note| Kind::Note {
        note,
        velocity: 129,
    };
    assert_eq!(
        events,
        [
            (0, 0, on(42)),
            (0, 1, on(43)),
            (5760, 0, on(44)),
            (5760, 1, on(45))
        ]
    );
}
