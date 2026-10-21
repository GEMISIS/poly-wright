use super::*;

fn ready(events: &[Event]) -> Vec<FrameReady> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::FrameReady(r) => Some(r.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_frame_is_copied_whole_first_then_by_damage() {
    let mut t = t().live();
    t.send(&frame(0, 1, 1));
    assert_eq!(t.sent(), vec![HostMsg::Release { slot: 0 }]);
    let first = ready(&t.events());
    assert_eq!(first.len(), 1);
    assert_eq!(
        (
            first[0].slot,
            first[0].seq,
            first[0].generation,
            first[0].dropped
        ),
        (0, 1, 1, 0)
    );
    assert_eq!(first[0].damage, None);
    // The first frame of a generation is copied whole even with damage.
    let rect = Rect::new(1, 2, 3, 4);
    t.send(&damaged(1, 2, vec![rect]));
    let second = ready(&t.events());
    assert_eq!(second[0].damage, Some(vec![rect]));
    // Frame 1 was never presented, so it counts as dropped.
    assert_eq!(second[0].dropped, 1);
    t.send(&damaged(2, 3, Vec::new()));
    assert_eq!(
        calls(&t.store.calls)[1..],
        [
            "copy 0 None".to_owned(),
            format!("copy 1 Some([{rect:?}])"),
            "copy 2 Some([])".to_owned()
        ]
    );
}

#[test]
fn the_first_frame_ignores_its_damage() {
    let mut t = t().live();
    t.send(&damaged(0, 1, vec![Rect::new(0, 0, 1, 1)]));
    assert_eq!(ready(&t.events())[0].damage, None);
}

#[test]
fn presented_sends_shown_for_the_newest_frame_only() {
    let mut t = t().live();
    t.send(&frame(0, 1, 1));
    t.send(&frame(1, 2, 1));
    t.sent();
    t.s.presented(1, t.now);
    assert!(t.sent().is_empty());
    t.s.presented(2, t.now);
    assert_eq!(t.sent(), vec![HostMsg::Shown { seq: 2 }]);
    t.s.presented(2, t.now);
    assert!(t.sent().is_empty());
    // Not connected: nothing to do.
    t.s.close(ByeReason::Closed);
    t.s.presented(3, t.now);
}

#[test]
fn max_fps_spaces_shown_out() {
    let mut capped = config();
    capped.max_fps = Some(10);
    let mut t = t_with(capped, Vec::new()).live();
    let start = t.now;
    let ms = Duration::from_millis;
    t.send(&frame(0, 1, 1));
    t.sent();
    t.s.presented(1, t.now);
    assert_eq!(t.sent(), vec![HostMsg::Shown { seq: 1 }]);
    // The next waits for the 100 ms gap.
    t.advance(ms(10));
    t.send(&frame(1, 2, 1));
    t.sent();
    t.s.presented(2, t.now);
    assert!(t.sent().is_empty());
    assert_eq!(t.s.deadline(), Some(start + ms(100)));
    t.advance(ms(50));
    assert!(t.sent().is_empty());
    t.advance(ms(40));
    assert_eq!(t.sent(), vec![HostMsg::Shown { seq: 2 }]);
    // Hidden, a held-back shown waits until the view shows again.
    t.advance(ms(20));
    t.send(&frame(2, 3, 1));
    t.sent();
    t.s.presented(3, t.now);
    t.s.set_visible(false, t.now);
    assert_eq!(t.s.deadline(), None);
    t.advance(ms(200));
    assert!(t.sent().is_empty());
    t.s.set_visible(true, t.now);
    t.s.tick(t.now);
    assert_eq!(t.sent(), vec![HostMsg::Shown { seq: 3 }]);
    // A cap of 0 is none.
    let mut uncapped = config();
    uncapped.max_fps = Some(0);
    let mut t = t_with(uncapped, Vec::new()).live();
    for seq in 1..=2 {
        t.send(&frame(seq as u32 - 1, seq, 1));
        t.sent();
        t.s.presented(seq, t.now);
        assert_eq!(t.sent(), vec![HostMsg::Shown { seq }]);
    }
}

#[test]
fn a_wrong_seq_is_refused_and_its_slot_released() {
    let mut t = t().live();
    t.send(&frame(0, 5, 1));
    assert_eq!(t.sent(), vec![HostMsg::Release { slot: 0 }]);
    assert!(
        matches!(&t.events()[..], [Event::Error(p)] if p.code == ErrorCode::BadFrame && p.message.contains("should be 1"))
    );
    // The count carries on from the refused frame.
    t.send(&frame(0, 6, 1));
    assert_eq!(ready(&t.events()).len(), 1);
}

#[test]
fn a_slot_that_doesnt_exist_is_refused() {
    let mut t = t().live();
    t.send(&frame(3, 1, 1));
    assert!(t.sent().is_empty());
    assert!(matches!(&t.events()[..], [Event::Error(p)] if p.message.contains("slots are 0 to 2")));
}

#[test]
fn a_held_slot_is_the_hosts() {
    let mut t = t().live();
    t.s.set_visible(false, t.now);
    t.send(&frame(0, 1, 1));
    t.send(&frame(0, 2, 1));
    assert!(t.sent().is_empty());
    assert!(
        matches!(&t.events()[..], [Event::Error(p)] if p.message.contains("host's until it sends release"))
    );
}

#[test]
fn a_generation_from_the_future_is_refused() {
    let mut t = t().live();
    t.send(&frame(0, 1, 7));
    assert!(
        matches!(&t.events()[..], [Event::Error(p)] if p.code == ErrorCode::BadFrame && p.message.contains("generation 7"))
    );
}

#[test]
fn bad_damage_is_refused() {
    let mut t = t().live();
    t.send(&damaged(0, 1, vec![Rect::new(0, 0, 1, 1); 33]));
    t.send(&damaged(0, 2, vec![Rect::new(60, 0, 5, 1)]));
    t.send(&damaged(0, 3, vec![Rect::new(0, 0, 0, 1)]));
    t.send(&damaged(0, 4, vec![Rect::new(0, 30, 1, 3)]));
    let messages: Vec<String> = t
        .events()
        .into_iter()
        .filter_map(|e| match e {
            Event::Error(p) => Some(p.message),
            _ => None,
        })
        .collect();
    assert_eq!(messages.len(), 4);
    assert!(messages[0].contains("33 damage rects"));
    assert!(messages[1].contains("[60, 0, 5, 1]"));
    assert_eq!(t.sent(), vec![HostMsg::Release { slot: 0 }; 4]);
}

#[test]
fn stale_frames_are_ignored_until_there_are_too_many() {
    let mut t = t().live();
    t.send(&frame(0, 1, 1));
    t.s.resize(Size::new(32, 32, 1.0), t.now);
    t.sent();
    t.events();
    for seq in 2..=4 {
        t.send(&frame(0, seq, 1));
    }
    assert!(t.events().is_empty());
    t.send(&frame(1, 5, 1));
    assert!(matches!(&t.events()[..], [Event::Error(p)] if p.code == ErrorCode::StaleGeneration));
    // The seq goes on from the stale frames.
    t.send(&frame(0, 6, 2));
    assert_eq!(ready(&t.events())[0].generation, 2);
}

#[test]
fn a_frames_file_that_cant_be_read_ends_the_connection() {
    let mut t = t().live();
    t.store.fail_copy.store(true, Ordering::SeqCst);
    t.send(&frame(0, 1, 1));
    assert_eq!(
        t.sent(),
        vec![HostMsg::Bye {
            reason: ByeReason::Closed
        }]
    );
    let events = t.events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Error(p) if p.code == ErrorCode::FramesFile))
    );
    assert!(events.contains(&Event::Ended(EndReason::FramesFile)));
}

#[test]
fn hidden_throttle_holds_frames_and_withholds_shown() {
    let mut t = t().live();
    t.send(&frame(0, 1, 1));
    t.sent();
    t.events();
    t.s.set_visible(false, t.now);
    t.s.set_visible(false, t.now);
    assert!(t.sent().is_empty());
    // Presented while hidden: the shown waits.
    t.s.presented(1, t.now);
    t.send(&frame(1, 2, 1));
    t.send(&frame(2, 3, 1));
    assert!(t.sent().is_empty());
    assert!(ready(&t.events()).is_empty());
    assert_eq!(t.s.deadline(), None);
    t.s.set_visible(true, t.now);
    assert_eq!(
        t.sent(),
        vec![
            HostMsg::Shown { seq: 1 },
            HostMsg::Release { slot: 1 },
            HostMsg::Release { slot: 2 }
        ]
    );
    let shown = ready(&t.events());
    assert_eq!(shown.iter().map(|r| r.seq).collect::<Vec<_>>(), vec![2, 3]);
    assert_eq!(shown[1].dropped, 1);
}

#[test]
fn hidden_pause_also_tells_the_app() {
    let mut c = config();
    c.hidden = Hidden::Pause;
    let mut t = t_with(c, Vec::new());
    t.s.set_visible(false, t.now);
    t.s.connect(t.now);
    t.send(&hello());
    assert_eq!(t.sent().last(), Some(&HostMsg::Visible { visible: false }));
    t.s.set_visible(true, t.now);
    assert_eq!(t.sent(), vec![HostMsg::Visible { visible: true }]);
    t.s.set_visible(false, t.now);
    assert_eq!(t.sent(), vec![HostMsg::Visible { visible: false }]);
}

#[test]
fn showing_a_view_with_no_connection_does_nothing() {
    let mut t = t();
    t.s.set_visible(false, t.now);
    t.s.set_visible(true, t.now);
    assert!(t.sent().is_empty());
}

#[test]
fn a_held_frame_that_cant_be_read_ends_the_connection_on_show() {
    let mut t = t().live();
    t.s.set_visible(false, t.now);
    t.send(&frame(0, 1, 1));
    t.store.fail_copy.store(true, Ordering::SeqCst);
    t.s.set_visible(true, t.now);
    assert!(t.events().contains(&Event::Ended(EndReason::FramesFile)));
}

#[test]
fn a_backend_failure_while_flushing_drops_the_rest() {
    let gpu = FakeBackend::new("iosurface");
    let mut c = config();
    c.profiles = vec!["iosurface".to_owned()];
    let mut t = t_with(c, vec![Box::new(gpu.clone())]);
    t.s.connect(t.now);
    t.send(&hello_with(&["bgra8"], &["iosurface"]));
    t.s.set_visible(false, t.now);
    t.send(&frame(0, 1, 1));
    t.send(&frame(1, 2, 1));
    t.sent();
    gpu.fail_frame.store(true, Ordering::SeqCst);
    t.s.set_visible(true, t.now);
    assert!(matches!(&t.sent()[..], [HostMsg::Resize(r)] if r.generation == 2));
    assert_eq!(calls(&gpu.calls).len(), 2);
}

#[test]
fn a_view_stalls_without_frames_while_visible() {
    let mut t = t().live();
    t.advance(Duration::from_secs(5));
    assert!(
        t.events()
            .iter()
            .any(|e| matches!(e, Event::Descriptor(d) if d.status == Status::Stalled))
    );
    assert_eq!(t.s.deadline(), None);
    t.send(&frame(0, 1, 1));
    assert!(
        t.events()
            .iter()
            .any(|e| matches!(e, Event::Descriptor(d) if d.status == Status::Live))
    );
    // Hidden, it never stalls; shown again, the clock restarts.
    t.s.set_visible(false, t.now);
    t.advance(Duration::from_secs(10));
    t.s.set_visible(true, t.now);
    assert_eq!(t.s.deadline(), Some(t.now + Duration::from_secs(5)));
}

#[test]
fn resize_goes_at_once_then_debounces() {
    let mut t = t().live();
    t.s.resize(Size::new(100, 50, 2.0), t.now);
    let sent = t.sent();
    assert!(matches!(&sent[..], [HostMsg::Resize(r)]
        if (r.width, r.height, r.stride, r.slot_bytes, r.generation) == (100, 50, 400, 20000, 2)
        && r.file.as_deref() == Some("fake/f2") && r.profile.is_none()));
    assert!(
        t.events()
            .iter()
            .any(|e| matches!(e, Event::Descriptor(d) if d.generation == 2 && d.width == 100))
    );
    t.advance(Duration::from_millis(10));
    t.s.resize(Size::new(120, 50, 2.0), t.now);
    t.advance(Duration::from_millis(30));
    t.s.resize(Size::new(140, 50, 2.0), t.now);
    assert!(t.sent().is_empty());
    t.advance(Duration::from_millis(49));
    assert!(t.sent().is_empty());
    t.advance(Duration::from_millis(1));
    assert!(matches!(&t.sent()[..], [HostMsg::Resize(r)] if r.width == 140 && r.generation == 3));
    // After a quiet window the next one goes at once again.
    t.advance(Duration::from_millis(50));
    t.s.resize(Size::new(140, 50, 2.0), t.now);
    assert!(t.sent().is_empty());
    t.s.resize(Size::new(150, 50, 2.0), t.now);
    assert!(t.sent().is_empty());
}

#[test]
fn a_resize_before_connecting_sets_the_welcome_size() {
    let mut t = t();
    t.s.resize(Size::new(0, 10000, f64::NAN), t.now);
    t.s.resize(Size::new(40, 30, 1.5), t.now);
    t.s.connect(t.now);
    t.send(&hello());
    let w = welcome(&t.sent());
    assert_eq!((w.width, w.height, w.scale), (40, 30, 1.5));
    let mut t = self::t();
    t.s.resize(Size::new(0, 10000, -1.0), t.now);
    t.s.connect(t.now);
    t.send(&hello());
    let w = welcome(&t.sent());
    assert_eq!((w.width, w.height, w.scale), (1, 8192, 1.0));
}

#[test]
fn a_resize_whose_file_cant_be_created_ends_the_connection() {
    let mut t = t().live();
    t.store.fail_create.store(true, Ordering::SeqCst);
    t.s.resize(Size::new(10, 10, 1.0), t.now);
    assert_eq!(
        t.sent(),
        vec![HostMsg::Bye {
            reason: ByeReason::Closed
        }]
    );
    assert!(t.events().contains(&Event::Ended(EndReason::Io)));
}
