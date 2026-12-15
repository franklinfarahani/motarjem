use super::windows::init_ui;
use super::{Studio, Tab, view, windows::dialogs};
use gpui::*;
use gpui_component::Root;
use motarjem::{
    catalog::MODELS,
    library::{FONTS, Library, NOTO},
    media::Cue,
};
use std::time::Duration;

#[::core::prelude::v1::test]
#[ignore = "exercises native GPUI and DirectWrite on Windows"]
fn render_windows_studio() {
    // Post to the hidden window without moving the system pointer.
    fn pointer_gesture(w: &Window, start: Point<Pixels>, end: Point<Pixels>) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};
        let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(w).unwrap().as_raw()
        else {
            unreachable!()
        };
        for (msg, buttons, p) in [
            (WM_MOUSEMOVE, 0, start),
            (WM_LBUTTONDOWN, 1, start),
            (WM_MOUSEMOVE, 1, end),
            (WM_LBUTTONUP, 0, end),
        ] {
            let x = (f32::from(p.x) * w.scale_factor()).round() as isize;
            let y = (f32::from(p.y) * w.scale_factor()).round() as isize;
            unsafe {
                assert_ne!(
                    PostMessageW(handle.hwnd.get() as HWND, msg, buttons, x | (y << 16)),
                    0
                );
            }
        }
    }
    fn press(key: &str, w: &mut Window, cx: &mut App) {
        w.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
    }
    use std::sync::atomic::{AtomicBool, Ordering};
    let passed = std::sync::Arc::new(AtomicBool::new(false));
    let result = passed.clone();
    Application::new().with_assets(view::Assets).run(move |cx| {
        init_ui(cx);
        let mut studio = None;
        let window = cx
            .open_window(
                WindowOptions {
                    titlebar: Some(gpui_component::TitleBar::title_bar_options()),
                    show: false,
                    focus: false,
                    window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                        None,
                        size(px(950.), px(620.)),
                        cx,
                    ))),
                    ..Default::default()
                },
                |w, cx| {
                    let view = cx.new(|cx| Studio::new(w, cx));
                    studio = Some(view.clone());
                    cx.new(|cx| Root::new(view, w, cx))
                },
            )
            .unwrap();
        let studio = studio.unwrap();
        let prefs = tempfile::tempdir().unwrap();
        studio.update(cx, |s, _| {
            s.db = Library(prefs.path().to_owned());
            s.prefs.font = NOTO.into();
        });
        AnyWindowHandle::from(window)
            .update(cx, |_, w, cx| {
                w.draw(cx).clear();
                press("ctrl-0", w, cx);
                press("ctrl-=", w, cx);
                assert_eq!(studio.read(cx).prefs.zoom, 110);
                press("ctrl-0", w, cx);
                assert_eq!(studio.read(cx).prefs.zoom, 100);
            })
            .unwrap();
        for (fa, zoom) in [
            (false, 100),
            (true, 80),
            (false, 150),
            (true, 150),
            (true, 100),
        ] {
            AnyWindowHandle::from(window)
                .update(cx, |_, w, cx| {
                    studio.update(cx, |s, cx| {
                        s.prefs.fa = fa;
                        if zoom != s.prefs.zoom as i16 {
                            s.zoom(zoom - s.prefs.zoom as i16, w, cx);
                        }
                    });
                })
                .unwrap();
            for tab in [
                Tab::Studio,
                Tab::Models,
                Tab::Fonts,
                Tab::Tools,
                Tab::Studio,
            ] {
                studio.update(cx, |s, cx| {
                    s.tab = tab;
                    s.prefs.fa = fa;
                    s.ready();
                    if tab == Tab::Tools && s.cues.is_empty() {
                        s.video = Some("sample.mp4".into());
                        s.cues.push(Cue {
                            start: 0,
                            end: 3000,
                            text: "سلام دنیا".into(),
                        });
                        s.timeline.set_duration(10_000, &s.cues);
                        s.frame = Some(s.typesetter.borrow_mut().line(&s.cues[0].text, 1., 360).0);
                        s.refresh_lines(cx);
                    }
                    cx.notify();
                });
                AnyWindowHandle::from(window)
                    .update(cx, |_, w, cx| {
                        w.refresh();
                        w.draw(cx).clear();
                    })
                    .unwrap();
                if tab == Tab::Models {
                    let scroll = studio.read(cx).packs_scroll.clone();
                    // Skip the two section headings, including the one before translation models.
                    let speech = MODELS
                        .iter()
                        .filter(|model| !Studio::is_translator(model.id))
                        .count();
                    let height = scroll.bounds_for_item(1).unwrap().size.height;
                    for i in 0..MODELS.len() {
                        let index = i + 1 + usize::from(i >= speech);
                        let bounds = scroll.bounds_for_item(index).unwrap();
                        assert_eq!(
                            bounds.size.height, height,
                            "Model row {i} at {zoom}% (fa={fa})"
                        );
                    }
                }
                if tab == Tab::Models && fa && zoom == 100 {
                    AnyWindowHandle::from(window)
                        .update(cx, |_, w, cx| {
                            let input = studio.read(cx).search.clone();
                            w.focus(&input.read(cx).focus);
                            let caret_x = |w: &mut Window, cx: &mut App| {
                                w.draw(cx).clear();
                                input.update(cx, |s, cx| {
                                    s.bounds_for_range(s.selected(), Bounds::default(), w, cx)
                                        .expect("visible search caret")
                                        .left()
                                })
                            };
                            input.update(cx, |s, cx| s.replace(None, "ترجمه به فارسی", cx));
                            let end = caret_x(w, cx);
                            press("shift-right", w, cx);
                            assert!(
                                caret_x(w, cx) > end,
                                "Right must move toward the start of Persian text"
                            );
                            let selection = input.read(cx).selection();
                            assert_eq!(selection.range, 13..14);
                            assert!(selection.reversed);
                            press("backspace", w, cx);
                            assert_eq!(input.read(cx).value(), "ترجمه به فارس");
                            press("ctrl-z", w, cx);
                            assert_eq!(input.read(cx).value(), "ترجمه به فارسی");
                            press("ctrl-a", w, cx);
                            input.update(cx, |s, cx| {
                                s.replace(None, "MADLAD-400\r\nترجمه به فارسی", cx)
                            });
                            press("enter", w, cx);
                            assert_eq!(input.read(cx).value(), "MADLAD-400 ترجمه به فارسی");
                            assert!(caret_x(w, cx) > px(0.));
                            input.update(cx, |s, cx| s.reset(cx));
                            w.focus(&studio.read(cx).focus);
                            w.draw(cx).clear();
                        })
                        .unwrap();
                }
                if tab == Tab::Fonts && fa && zoom == 150 {
                    AnyWindowHandle::from(window)
                        .update(cx, |_, w, cx| {
                            let scroll = studio.read(cx).packs_scroll.clone();
                            w.focus(&studio.read(cx).focus);
                            assert_eq!(scroll.offset().y, px(0.));
                            for _ in 0..20 {
                                w.focus_next();
                                w.draw(cx).clear();
                                if scroll.offset().y < px(0.) {
                                    break;
                                }
                            }
                            assert!(
                                scroll.offset().y < px(0.),
                                "Tab left focus outside the font list"
                            );
                        })
                        .unwrap();
                }
                if tab == Tab::Fonts {
                    let labels = studio.read(cx).labels.borrow();
                    assert!(FONTS.iter().all(|font| labels.contains_key(&(
                        font.name.clone(),
                        0,
                        0,
                        0
                    ))));
                }
            }
            let bounds = studio.read(cx).seek_track.bounds();
            assert!(f32::from(bounds.size.width) > 150., "Missing seek bar");
            let viewport = AnyWindowHandle::from(window)
                .update(cx, |_, w, _| w.viewport_size())
                .unwrap();
            assert!(
                bounds.bottom() < viewport.height
                    && bounds.left() >= px(0.)
                    && bounds.right() <= viewport.width
            );
            assert_eq!(studio.read(cx).prefs.zoom as i16, zoom);
            let regular = studio.read(cx).preview_size;
            assert!(regular.height >= px(285.), "Preview too small at {zoom}%");
            assert!((regular.width * (16. / 9.) - regular.height).abs() < px(1.));
            // The transcript has a 16px inset. The preview should leave only the
            // normal (16px) or compact (10px) gutters around its widest child.
            let pane_width = studio.read(cx).transcript_scroll.viewport_bounds().left() - px(16.);
            let controls = AnyWindowHandle::from(window)
                .update(cx, |_, w, cx| studio.read(cx).playback_min_size(w))
                .unwrap();
            let gutter = (pane_width - regular.width.max(px(controls.width))) / 2.;
            assert!(
                (px(9.)..=px(17.)).contains(&gutter),
                "Unexpected preview width {pane_width:?} for {regular:?} at {zoom}% (fa={fa})"
            );
            assert!(
                studio
                    .read(cx)
                    .transcript_scroll
                    .viewport_bounds()
                    .size
                    .height
                    >= px(270.)
            );
            AnyWindowHandle::from(window)
                .update(cx, |_, w, cx| {
                    studio.update(cx, |s, cx| {
                        s.fill.open = true;
                        s.inspector_scroll.scroll_to_top_of_item(2);
                        cx.notify();
                    });
                    w.refresh();
                    w.draw(cx).clear();
                    assert_eq!(studio.read(cx).preview_size, regular);
                    studio.update(cx, |s, cx| s.fill.check_field(w, cx));
                    let inspector = studio.read(cx).inspector_scroll.bounds();
                    studio
                        .read(cx)
                        .sliders
                        .check_edges(inspector, studio.read(cx).scale());
                    assert!(inspector.left() > bounds.right());
                    assert!((inspector.right() - viewport.width).abs() < px(1.));
                    let expected = (viewport.width * 0.22).clamp(px(252.), px(304.));
                    assert!((inspector.size.width + px(1.) - expected).abs() < px(1.));
                    assert!(
                        studio.read(cx).transcript_scroll.viewport_bounds().right()
                            <= inspector.left()
                    );
                    press("escape", w, cx);
                    assert!(!studio.read(cx).fill.open);
                    studio.update(cx, |s, cx| {
                        s.video = None;
                        s.edit(0, w, cx);
                    });
                    w.refresh();
                    w.draw(cx).clear();
                    let input = studio.read(cx).draft.as_ref().unwrap().clone();
                    input.update(cx, |input, cx| {
                        input.replace_text_in_range(Some(0..9), "من گرسنمه.\n123", w, cx);
                        assert_eq!(input.value(), "من گرسنمه.\n123");
                        assert_eq!(
                            input.text_for_range(11..14, &mut None, w, cx).unwrap(),
                            "123"
                        );
                    });
                    w.draw(cx).clear();
                    assert!(studio.read(cx).has_unsaved_edits(cx));
                    let before = studio.read(cx).prefs.light_mode;
                    studio.update(cx, |s, cx| s.toggle_theme(cx));
                    w.draw(cx).clear();
                    assert_eq!(studio.read(cx).db.load().light_mode, !before);
                    assert_eq!(input.read(cx).value(), "من گرسنمه.\n123");
                    assert_eq!(
                        gpui_component::Theme::global(cx).font_size,
                        px(18. * zoom as f32 / 100.)
                    );
                    press("ctrl-z", w, cx);
                    assert!(!studio.read(cx).has_unsaved_edits(cx));
                    assert_eq!(input.read(cx).value(), "سلام دنیا");
                    press("ctrl-y", w, cx);
                    assert_eq!(input.read(cx).value(), "من گرسنمه.\n123");
                    press("ctrl-a", w, cx);
                    press("1", w, cx);
                    press("enter", w, cx);
                    press("2", w, cx);
                    assert_eq!(input.read(cx).value(), "1\n2");
                    press("escape", w, cx);
                    assert!(studio.read(cx).draft.is_none());
                    studio.update(cx, |s, cx| {
                        assert_eq!(s.cues[0].text, "سلام دنیا");
                        s.edit(0, w, cx);
                        s.draft.as_ref().unwrap().update(cx, |input, cx| {
                            input.replace_text_in_range(Some(0..9), "سلام 123!", w, cx);
                        });
                    });
                    w.draw(cx).clear();
                    press("ctrl-enter", w, cx);
                    studio.update(cx, |s, cx| {
                        assert_eq!(s.cues[0].text, "سلام 123!");
                        assert!(s.has_unsaved_edits(cx));
                        s.edited = false;
                        s.cues[0].text = "سلام دنیا".into();
                        s.refresh_lines(cx);
                        s.video = Some("sample.mp4".into());
                    });
                })
                .unwrap();
        }
        AnyWindowHandle::from(window)
            .update(cx, |_, w, cx| {
                // A jump across unmeasured rows must expose the target without
                // rasterizing every preceding line. Keep the editor's own keys.
                studio.update(cx, |s, cx| {
                    s.cues.extend((1..250).map(|i| Cue {
                        start: i * 1000,
                        end: (i + 1) * 1000,
                        text: "امروز می‌خواهیم دربارهٔ تهران صحبت کنیم.".repeat((i % 3 + 1) as usize),
                    }));
                    s.timeline.set_duration(250_000, &s.cues);
                    s.refresh_lines(cx);
                    assert!(s.lines.is_empty());
                    s.reveal_cue(180);
                    cx.notify();
                });
                w.refresh();
                w.draw(cx).clear();
                assert!(studio.read(cx).lines.contains_key(&180));
                assert!(studio.read(cx).lines.len() < 25);
                let scroll = studio.read(cx).transcript_scroll.clone();
                scroll.scroll_to(ListOffset {
                    item_ix: 180,
                    offset_in_item: px(12.),
                });
                w.refresh();
                w.draw(cx).clear();
                assert_eq!(scroll.logical_scroll_top().offset_in_item, px(12.));
                studio.update(cx, |s, cx| s.toggle_theme(cx));
                w.draw(cx).clear();
                let top = scroll.logical_scroll_top();
                assert_eq!(top.item_ix, 180);
                assert_eq!(top.offset_in_item, px(12.));
                studio.update(cx, |s, cx| {
                    s.video = None;
                    s.click_cue(180, 1, w, cx);
                    assert_eq!(s.timeline.position(), 180_000);
                    assert!(s.draft.is_none());
                    s.click_cue(180, 2, w, cx);
                    assert_eq!(
                        s.draft.as_ref().map(|input| input.read(cx).draft.index),
                        Some(180)
                    );
                });
                w.draw(cx).clear();
                press("pagedown", w, cx);
                assert_eq!(studio.read(cx).timeline.position(), 180_000);
                press("escape", w, cx);
                assert!(studio.read(cx).draft.is_none());
                w.draw(cx).clear();
                press("pagedown", w, cx);
                assert_eq!(studio.read(cx).timeline.position(), 181_000);
                press("pageup", w, cx);
                assert_eq!(studio.read(cx).timeline.position(), 180_000);
                // The last cue ends exactly at the video duration.
                studio.update(cx, |s, cx| {
                    s.move_playhead(249_999);
                    assert_eq!(s.timeline.selected(), Some(249));
                    s.finish_playback(cx);
                    assert_eq!(s.timeline.position(), 250_000);
                    assert_eq!(s.timeline.selected(), None);
                    s.move_playhead(249_999);
                    // End routes through seek. The UI Automation test drives the
                    // actual key with a video loaded and the slider in focus.
                    s.seek(s.timeline.duration(), cx);
                    assert_eq!(s.timeline.position(), 250_000);
                    assert_eq!(s.timeline.selected(), None);
                    s.cues.truncate(1);
                    s.timeline.select_cue(0, &s.cues);
                    s.timeline.set_duration(10_000, &s.cues);
                    s.refresh_lines(cx);
                });

                studio.update(cx, |s, cx| {
                    s.video = None;
                    s.check_draft_placement(w, cx);
                    // Simulate a playing frame with a visible cue, without starting a decoder.
                    s.timeline.select_cue(0, &s.cues);
                    s.frame = Some(s.typesetter.borrow_mut().line(&s.cues[0].text, 1., 360).0);
                    s.appearance.max_width = 92;
                    s.edited = true;
                    s.prefs.caption_x = 50;
                    s.prefs.caption_y = 75;
                    cx.notify();
                });
                w.refresh();
                w.draw(cx).clear();
                let handle_bounds = studio.read(cx).caption_handle.bounds();
                let frame_width = studio.read(cx).preview_size.width;
                assert!(
                    handle_bounds.size.width >= frame_width * 0.92,
                    "The drag target must reach both aligned edges of a wide caption"
                );
                let start = handle_bounds.center();
                let end = start + point(px(20.), px(-35.));
                pointer_gesture(w, start, end);
                dialogs::picker_test::cancel_close(w);
            })
            .unwrap();
        cx.spawn(async move |cx| {
            use dialogs::picker_test::{CANCELLED, SAMPLE};
            let _prefs = prefs;
            let sample =
                std::env::var_os("MOTARJEM_SAMPLE").map(|p| std::path::absolute(p).unwrap());
            for _ in 0..200 {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
                let done = cx
                    .update(|app| {
                        let s = studio.read(app);
                        if s.edited {
                            if CANCELLED.swap(false, Ordering::SeqCst) {
                                AnyWindowHandle::from(window)
                                    .update(app, |_, w, cx| {
                                        studio.update(cx, |s, cx| {
                                            assert!(s.drag.is_none());
                                            let saved = s.db.load();
                                            assert!(
                                                saved.caption_x > 50 && saved.caption_y < 75,
                                                "caption drag did not persist"
                                            );
                                            s.frame = None;
                                            s.video = Some("sample.mp4".into());
                                            s.edited = false;
                                            s.browse(w, cx);
                                        })
                                    })
                                    .unwrap();
                            }
                            return false;
                        }
                        if s.busy {
                            return false;
                        }
                        if let Some(path) = SAMPLE.get() {
                            return s.video.as_ref() == Some(path)
                                && s.timeline.duration() > 0
                                && s.frame.is_some();
                        }
                        if !CANCELLED.load(Ordering::SeqCst)
                            || s.video != Some("sample.mp4".into())
                            || s.cues.first().is_none_or(|c| c.text != "سلام دنیا")
                        {
                            return false;
                        }
                        let Some(path) = &sample else {
                            return true;
                        };
                        SAMPLE.set(path.clone()).unwrap();
                        AnyWindowHandle::from(window)
                            .update(app, |_, w, cx| {
                                // Open the sample through the drop zone, outside its button.
                                studio.update(cx, |s, cx| {
                                    s.video = None;
                                    s.cues.clear();
                                    s.timeline = Default::default();
                                    cx.notify();
                                });
                                w.refresh();
                                w.draw(cx).clear();
                                let position = point(
                                    w.viewport_size().width / 2.,
                                    w.viewport_size().height / 2.,
                                );
                                pointer_gesture(w, position, position);
                            })
                            .unwrap();
                        false
                    })
                    .unwrap();
                if done {
                    if sample.is_some() {
                        // Exercise the native automation bridge without installing speech models.
                        studio
                            .update(cx, |s, cx| {
                                s.prefs.fa = false;
                                s.appearance = Default::default();
                                let duration = s.timeline.duration();
                                s.cues = vec![
                                    Cue {
                                        start: 0,
                                        end: duration / 3,
                                        text: "سلام 123".into(),
                                    },
                                    Cue {
                                        start: duration / 3,
                                        end: duration * 2 / 3,
                                        text: "  ".into(),
                                    },
                                ];
                                s.refresh_lines(cx);
                                s.move_playhead(0);
                                s.preview(cx);
                            })
                            .unwrap();
                        let output = cx
                            .background_executor()
                            .spawn(async {
                                std::process::Command::new("pwsh")
                                    .args([
                                        "-NoProfile",
                                        "-File",
                                        "tests/accessibility.ps1",
                                        "-CaptionProcessId",
                                    ])
                                    .arg(std::process::id().to_string())
                                    .output()
                            })
                            .await;
                        match output {
                            Ok(run) if run.status.success() => {}
                            Ok(run) => {
                                eprintln!("{}", String::from_utf8_lossy(&run.stderr));
                                break;
                            }
                            Err(err) => {
                                eprintln!("Could not launch PowerShell for sidebar checks: {err}");
                                break;
                            }
                        }
                    }
                    result.store(true, Ordering::SeqCst);
                    break;
                }
            }
            cx.update(|app| app.quit()).unwrap();
        })
        .detach();
    });
    assert!(
        passed.load(Ordering::SeqCst),
        "Video picker, close confirmation or caption automation failed"
    );
}
