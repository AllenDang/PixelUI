//! Run the X11 fixture or Gallery event loop and deliver the resulting native events.

use super::*;

pub(super) fn run_mode<const GALLERY: bool>(
    #[cfg(feature = "shell-fixtures")] mode: Mode,
    #[cfg(feature = "gallery-probe")] startup: Option<crate::Startup>,
) -> Result<()> {
    #[cfg(feature = "shell-fixtures")]
    let pair = !GALLERY
        && match mode {
            Mode::Single => false,
            Mode::Pair => true,
            #[cfg(feature = "atspi-transport")]
            Mode::Atspi => false,
            #[cfg(feature = "xim-probe")]
            Mode::XimPair => true,
            #[cfg(feature = "widget-probe")]
            Mode::WidgetXimPair => true,
        };
    #[cfg(all(feature = "xim-probe", feature = "shell-fixtures"))]
    let widget = GALLERY
        || match mode {
            #[cfg(feature = "widget-probe")]
            Mode::WidgetXimPair => true,
            _ => false,
        };
    #[cfg(feature = "gallery-probe")]
    let gallery = GALLERY;
    #[cfg(feature = "gallery-probe")]
    let (mut host, initial) = startup.unzip();
    #[cfg(feature = "gallery-xlib-clipboard-probe")]
    let mut clipboard = gallery.then(clipboard::Clipboard::default);
    #[cfg(all(
        feature = "gallery-probe",
        not(feature = "gallery-xlib-clipboard-probe")
    ))]
    let mut clipboard = gallery.then(pixelui::desktop::NativeX11SystemClipboard::default);
    #[cfg(feature = "shell-fixtures")]
    let contents = |title: &str| {
        #[cfg(feature = "widget-probe")]
        if widget {
            return Contents::editor(title);
        }
        let _ = title;
        Contents::toggle()
    };
    #[cfg(feature = "gallery-xlib-clipboard-probe")]
    if gallery {
        clipboard::enable_threads()?;
    }
    // SAFETY: main-thread-only Xlib calls. Each pointer is checked immediately
    // after allocation. The C image owns enough tightly packed, 32-bit rows for
    // the supported probe depth; all pixel writes are within that extent.
    unsafe {
        let display = Display(NonNull::new(XOpenDisplay(null())).ok_or("no X11 display")?);
        let dpy = display.0.as_ptr();
        // The standalone probe owns the Xlib connections; the production
        // PixelUI library doesn't install this process-wide callback.
        PREVIOUS_ERROR_HANDLER.get_or_init(|| XSetErrorHandler(Some(handle_x_error)));
        let screen = XDefaultScreen(dpy);
        if XDefaultDepth(dpy, screen) != 24 {
            return Err("probe expects a 24-bit X11 visual".into());
        }
        let detectable_repeat = XkbSetDetectableAutoRepeat(dpy, 1, null_mut()) != 0;
        let close = XInternAtom(dpy, c"WM_DELETE_WINDOW".as_ptr(), 0);
        let protocols = XInternAtom(dpy, c"WM_PROTOCOLS".as_ptr(), 0);
        let visual = XDefaultVisual(dpy, screen);
        #[cfg(all(feature = "xim-probe", feature = "shell-fixtures"))]
        let method = (widget || matches!(mode, Mode::XimPair))
            .then(|| crate::xim::Method::open(dpy))
            .transpose()?;
        #[cfg(not(feature = "shell-fixtures"))]
        let method = Some(crate::xim::Method::open(dpy)?);
        let mut windows = Vec::new();
        #[cfg(feature = "gallery-probe")]
        if let Some(initial) = initial {
            for (index, frame) in initial.enumerate() {
                windows.push(ProbeWindow::prepare(
                    &display,
                    #[cfg(feature = "shell-fixtures")]
                    TITLE,
                    if index == 0 { 0 } else { 28 },
                    close,
                    Contents::Editor(frame),
                )?);
            }
        }
        #[cfg(feature = "shell-fixtures")]
        if !GALLERY {
            windows.push(ProbeWindow::prepare(
                &display,
                TITLE,
                0,
                close,
                contents(TITLE)?,
            )?);
            if pair {
                windows.push(ProbeWindow::prepare(
                    &display,
                    PEER_TITLE,
                    WIDTH + 40,
                    close,
                    contents(PEER_TITLE)?,
                )?);
            }
        }
        #[cfg(feature = "gallery-probe")]
        let drops = gallery.then(|| drop::Atoms::new(&display));
        #[cfg(feature = "gallery-ax-probe")]
        let mut mailbox = gallery.then(crate::gallery_ax::Mailbox::new).transpose()?;
        #[cfg(feature = "gallery-probe")]
        if gallery {
            for entry in &mut windows {
                entry.attach_gallery(
                    method.as_ref(),
                    drops.as_ref(),
                    #[cfg(feature = "gallery-ax-probe")]
                    mailbox.as_mut(),
                )?;
            }
        }
        #[cfg(all(feature = "xim-probe", feature = "shell-fixtures"))]
        if !GALLERY && let Some(method) = &method {
            for (entry, title) in windows.iter_mut().zip([TITLE, PEER_TITLE]) {
                entry.attach_ime(method, Some(title), !widget)?;
            }
        }
        for entry in &windows {
            entry.show();
        }
        XFlush(dpy);
        #[cfg(feature = "atspi-transport")]
        let mut bridge = matches!(mode, Mode::Atspi)
            .then(|| crate::ax::Bridge::open(XConnectionNumber(dpy)))
            .transpose()?;
        let mut event = XEvent { padding: [0; 24] };
        let mut keys_down = [false; 256];
        while !windows.is_empty() {
            #[cfg(feature = "gallery-ax-probe")]
            let mut ax_event = None;
            #[cfg(feature = "gallery-ax-probe")]
            if let Some(mailbox) = mailbox.as_mut() {
                while let Some((id, message)) = mailbox.take()? {
                    if let Some(window) = windows
                        .iter()
                        .find(|entry| entry.ax.as_ref().is_some_and(|ax| ax.id == id))
                    {
                        ax_event = Some((window.window, message));
                        break;
                    }
                }
            }
            #[cfg(feature = "gallery-probe")]
            if gallery {
                let now = std::time::Instant::now();
                let mut deadline = None;
                for window in &mut windows {
                    if let Some(drops) = &drops {
                        let next = window
                            .incoming
                            .deadline(drops, &display, window.window, now);
                        deadline = deadline.into_iter().chain(next).min();
                    }
                    if let Some(frame) = window.frame.widget_mut() {
                        let (next, changed) = frame.tick(now, true);
                        deadline = deadline.into_iter().chain(next).min();
                        if changed {
                            #[cfg(feature = "gallery-ax-probe")]
                            if let Some(ax) = window.ax.as_mut() {
                                ax.update(frame, false);
                            }
                            window.present(visual, None)?;
                        }
                    }
                }
                #[cfg(feature = "gallery-ax-probe")]
                if let Some(mailbox) = &mailbox
                    && ax_event.is_none()
                    && XPending(dpy) == 0
                {
                    crate::deadline::wait_ax(XConnectionNumber(dpy), mailbox.fd(), deadline)?;
                    continue;
                }
                #[cfg(feature = "gallery-ax-probe")]
                let deadline = deadline.filter(|_| ax_event.is_none());
                if let Some(deadline) = deadline
                    && XPending(dpy) == 0
                {
                    crate::deadline::wait(XConnectionNumber(dpy), deadline)?;
                    continue;
                }
            }
            let mut expose = None;
            #[cfg(not(feature = "atspi-transport"))]
            let from_ax = false;
            #[cfg(feature = "atspi-transport")]
            let from_ax = if let Some(bridge) = bridge.as_mut() {
                let mut pending = bridge.dispatch(false);
                while pending == 0 && XPending(dpy) == 0 {
                    pending = bridge.dispatch(true);
                }
                for _ in 0..pending {
                    windows[0].frame.toggle_fixture()?.activate()?;
                }
                pending > 0
            } else {
                false
            };
            #[cfg(feature = "gallery-ax-probe")]
            let ax_window = ax_event.as_ref().map(|(window, _)| *window);
            #[cfg(not(feature = "gallery-ax-probe"))]
            let ax_window: Option<Window> = None;
            let mut repeat = false;
            let (selected, _private_key) = if let Some(window) = ax_window {
                (window, false)
            } else if from_ax {
                (windows[0].window, false)
            } else {
                XNextEvent(dpy, &mut event);
                if event.kind == 3 && !detectable_repeat && XPending(dpy) != 0 {
                    let mut next = XEvent { padding: [0; 24] };
                    XPeekEvent(dpy, &mut next);
                    if next.kind == 2
                        && next.pointer.time == event.pointer.time
                        && next.pointer.detail == event.pointer.detail
                        && next.header.window == event.header.window
                    {
                        continue;
                    }
                }
                if event.kind == 3
                    && let Some(down) = keys_down.get_mut(event.pointer.detail as usize)
                {
                    *down = false;
                } else if event.kind == 10 {
                    keys_down.fill(false);
                }
                // The XIM protocol still receives its non-key events. Never
                // offer a raw key from the focused private editor to Xlib's
                // IM filter, even if our XIC has already been unfocused.
                #[cfg(feature = "widget-probe")]
                let private_key = matches!(event.kind, 2 | 3)
                    && windows.iter().any(|entry| {
                        entry.window == event.header.window
                            && matches!(&entry.frame, Contents::Editor(panel) if panel.private_text_focus())
                    });
                #[cfg(not(feature = "widget-probe"))]
                let private_key = false;
                #[cfg(feature = "xim-probe")]
                if !private_key && method.is_some() && XFilterEvent(&mut event, 0) != 0 {
                    continue;
                }
                // XIM can filter and forward the same press. Count only the
                // delivered press, but still clear a physical release it consumes.
                if event.kind == 2
                    && let Some(down) = keys_down.get_mut(event.pointer.detail as usize)
                {
                    repeat = std::mem::replace(down, true);
                }
                let window = match event.kind {
                    17 => event.destroy.window,
                    22 => event.configure.window,
                    #[cfg(feature = "gallery-probe")]
                    31 => event.selection.requestor,
                    #[cfg(feature = "gallery-probe")]
                    property::PROPERTY_NOTIFY => event.property.header.window,
                    2..=10 | 12 | 33 => event.header.window,
                    _ => continue,
                };
                (window, private_key)
            };
            let from_ax = from_ax || ax_window.is_some();
            let Some(index) = windows.iter().position(|entry| {
                #[cfg(feature = "gallery-probe")]
                if !from_ax && matches!(event.kind, 31 | property::PROPERTY_NOTIFY) {
                    return entry.incoming.requestor() == Some(selected);
                }
                entry.window == selected
            }) else {
                continue;
            };
            if !from_ax && event.kind == 17 {
                #[cfg(feature = "gallery-probe")]
                if let Some(drops) = &drops {
                    windows[index].incoming.cancel(drops, &display, selected);
                }
                windows.swap_remove(index);
                continue;
            }
            if !from_ax && event.kind == 33 {
                let message = event.client;
                if message.message_type == protocols
                    && message.format == 32
                    && message.words[0] as c_ulong == close
                {
                    #[cfg(feature = "gallery-probe")]
                    if let Some(drops) = &drops {
                        windows[index].incoming.cancel(drops, &display, selected);
                    }
                    drop(windows.swap_remove(index));
                    XDestroyWindow(dpy, selected);
                } else {
                    #[cfg(feature = "gallery-probe")]
                    if let Some(drops) = &drops {
                        windows[index].incoming.message(drops, &display, message);
                    }
                }
                continue;
            }
            let entry = &mut windows[index];
            #[cfg(feature = "widget-probe")]
            let before = entry.frame.widget_mut().and_then(|panel| panel.text_node());
            #[cfg(feature = "gallery-ax-probe")]
            let initial = matches!(
                ax_event.as_ref(),
                Some((_, crate::gallery_ax::Event::Snapshot))
            );
            #[cfg(feature = "gallery-ax-probe")]
            if let Some((_, crate::gallery_ax::Event::Action(request))) = ax_event
                && let Some(frame) = entry.frame.widget_mut()
            {
                frame.accessibility_action(request);
            }
            #[cfg(not(feature = "xim-probe"))]
            let ime_handled = false;
            #[cfg(feature = "xim-probe")]
            let ime_handled = if !from_ax
                && !_private_key
                && let Some(context) = entry.xim.as_mut()
            {
                match event.kind {
                    #[cfg(feature = "shell-fixtures")]
                    9 | 10 if !widget => {
                        context.focus(event.kind == 9);
                        false
                    }
                    2 => context.key(
                        std::ptr::addr_of_mut!(event).cast(),
                        event.pointer.state,
                        &mut entry.frame,
                    )?,
                    _ => false,
                }
            } else {
                false
            };
            #[cfg(feature = "gallery-probe")]
            let mut children = Vec::new();
            if !from_ax && !ime_handled && matches!(event.kind, 4 | 5) {
                let button = event.pointer;
                entry.frame.input(Input::PointerMoved {
                    position: PointPx {
                        x: button.x,
                        y: button.y,
                    },
                })?;
                // Drain the synthesized move before the button can produce a second
                // message or change the retained state the first callback observes.
                #[cfg(feature = "gallery-probe")]
                if let (Some(host), Some(clipboard)) = (host.as_mut(), clipboard.as_mut()) {
                    children.extend(gallery::dispatch(
                        entry,
                        host,
                        #[cfg(not(feature = "gallery-gio-chooser-probe"))]
                        screen,
                        None,
                        clipboard,
                    )?);
                }
            }
            let ProbeWindow { frame, .. } = entry;
            if !from_ax && !ime_handled {
                match event.kind {
                    2 | 3 => {
                        let event_data = event.pointer;
                        let mut symbol = 0;
                        let mut consumed = 0;
                        if let Ok(code) = c_uchar::try_from(event_data.detail)
                            && XkbLookupKeySym(
                                dpy,
                                code,
                                event_data.state,
                                &mut consumed,
                                &mut symbol,
                            ) != 0
                            && let Ok(symbol) = u32::try_from(symbol)
                        {
                            let shift = event_data.state & 1 != 0;
                            let key = navigation(symbol, shift);
                            #[cfg(feature = "widget-probe")]
                            let key = if event.kind == 2 {
                                key_after_local_editor(
                                    frame,
                                    event_data.state,
                                    symbol,
                                    key,
                                    _private_key,
                                    repeat,
                                )
                            } else {
                                key
                            };
                            if let Some(key) = key.filter(|key| !repeat || *key != Key::Space) {
                                let phase = if event.kind == 2 {
                                    Phase::Pressed
                                } else {
                                    Phase::Released
                                };
                                frame.input(Input::Key { key, phase })?;
                            }
                        }
                    }
                    4 | 5 => {
                        let button = event.pointer;
                        if button.detail == 1 {
                            let phase = if event.kind == 4 {
                                Phase::Pressed
                            } else {
                                Phase::Released
                            };
                            frame.input(Input::PointerButton {
                                button: PointerButton::Primary,
                                phase,
                            })?;
                        } else if let Some(button) = match button.detail {
                            2 => Some(PointerButton::Middle),
                            3 => Some(PointerButton::Secondary),
                            _ => None,
                        } {
                            let phase = if event.kind == 4 {
                                Phase::Pressed
                            } else {
                                Phase::Released
                            };
                            frame.input(Input::PointerButton { button, phase })?;
                        } else if event.kind == 4 {
                            let (delta_x_px, delta_y_px) = match button.detail {
                                4 => (0, -32),
                                5 => (0, 32),
                                6 => (-32, 0),
                                7 => (32, 0),
                                _ => (0, 0),
                            };
                            if delta_x_px != 0 || delta_y_px != 0 {
                                frame.input(Input::Scroll {
                                    delta_x_px,
                                    delta_y_px,
                                })?;
                            }
                        }
                    }
                    6 | 7 => {
                        let p = event.pointer;
                        frame.input(Input::PointerMoved {
                            position: PointPx { x: p.x, y: p.y },
                        })?;
                    }
                    8 => frame.input(Input::PointerLeft)?,
                    9 | 10 => frame.input(Input::WindowFocused {
                        focused: event.kind == 9,
                    })?,
                    12 => {
                        let e = event.expose;
                        expose = Some(RectPx {
                            left: e.x,
                            top: e.y,
                            right: e.x.saturating_add(e.width),
                            bottom: e.y.saturating_add(e.height),
                        });
                    }
                    22 => {
                        let e = event.configure;
                        frame.resize(e.width, e.height, 1)?;
                    }
                    _ => {}
                }
            }
            #[cfg(feature = "gallery-ax-probe")]
            if !from_ax && event.kind == 22 {
                let e = event.configure;
                entry.accessibility_bounds(f64::from(e.width), f64::from(e.height));
            }
            #[cfg(feature = "gallery-probe")]
            if let (Some(host), Some(clipboard)) = (host.as_mut(), clipboard.as_mut()) {
                let files = if !from_ax && let Some(drops) = &drops {
                    let transfer = match event.kind {
                        31 => Some(drop::TransferEvent::Selection(event.selection)),
                        property::PROPERTY_NOTIFY => {
                            Some(drop::TransferEvent::Property(event.property))
                        }
                        _ => None,
                    };
                    transfer.map_or_else(Vec::new, |transfer| {
                        entry
                            .incoming
                            .received(drops, &display, entry.window, transfer)
                    })
                } else {
                    Vec::new()
                };
                for file in files.into_iter().map(Some).chain(std::iter::once(None)) {
                    children.extend(gallery::dispatch(
                        entry,
                        host,
                        #[cfg(not(feature = "gallery-gio-chooser-probe"))]
                        screen,
                        file,
                        clipboard,
                    )?);
                }
            }
            #[cfg(feature = "widget-probe")]
            if let Some(panel) = entry.frame.widget_mut()
                && let Some(context) = entry.xim.as_mut()
            {
                let after = panel.text_node();
                if before.is_some() && after.is_some() && before != after {
                    context.reset();
                }
                context.focus(after.is_some());
            }
            #[cfg(feature = "atspi-transport")]
            if let Some(bridge) = bridge.as_mut() {
                let (checked, focused) = entry.frame.toggle_fixture()?.accessible_state();
                bridge.update(checked, focused);
            }
            #[cfg(feature = "gallery-ax-probe")]
            if let Some(ax) = entry.ax.as_mut()
                && let Some(frame) = entry.frame.widget_mut()
            {
                ax.update(frame, initial);
            }
            entry.present(visual, expose)?;
            #[cfg(feature = "gallery-probe")]
            for child in children {
                let mut next = ProbeWindow::prepare(
                    &display,
                    #[cfg(feature = "shell-fixtures")]
                    "",
                    28,
                    close,
                    child,
                )?;
                next.attach_gallery(
                    method.as_ref(),
                    drops.as_ref(),
                    #[cfg(feature = "gallery-ax-probe")]
                    mailbox.as_mut(),
                )?;
                next.show();
                windows.push(next);
                XFlush(dpy);
            }
        }
    }
    Ok(())
}
