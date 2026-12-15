//! Run the Wayland fixture or Gallery until its last toplevel closes.

use super::*;

pub(super) fn run_mode<const GALLERY: bool>(
    #[cfg(feature = "shell-fixtures")] mode: Mode,
    #[cfg(feature = "gallery-probe")] startup: Option<crate::Startup>,
) -> Result<()> {
    let gallery_mode = GALLERY;
    #[cfg(feature = "shell-fixtures")]
    let pair = !gallery_mode && !matches!(mode, Mode::Single);
    #[cfg(all(feature = "text-v3-probe", feature = "shell-fixtures"))]
    let widget = GALLERY
        || match mode {
            #[cfg(feature = "widget-probe")]
            Mode::WidgetImePair => true,
            _ => false,
        };
    #[cfg(all(feature = "text-v3-probe", feature = "shell-fixtures"))]
    let use_text_input = widget || matches!(mode, Mode::ImePair);
    #[cfg(not(feature = "shell-fixtures"))]
    let (widget, use_text_input) = (true, true);
    #[cfg(feature = "shell-fixtures")]
    let contents = |title: &str| {
        #[cfg(feature = "widget-probe")]
        if widget {
            return Contents::editor(title);
        }
        let _ = title;
        Contents::toggle()
    };
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
    let q = queue.handle();
    let comp: wl_compositor::WlCompositor = globals.bind(&q, 4..=4, ())?;
    let shm: wl_shm::WlShm = globals.bind(&q, 1..=1, ())?;
    let shell: xdg_wm_base::XdgWmBase = globals.bind(&q, 1..=1, ())?;
    #[cfg(feature = "gallery-probe")]
    let (host, initial) = startup.unzip();
    #[cfg(feature = "gallery-probe")]
    let mut desktop = host
        .map(|host| -> Result<_> {
            Ok(gallery::Desktop::new(
                host,
                &conn,
                &globals,
                &q,
                #[cfg(feature = "gallery-fractional-probe")]
                fractional::Managers::bind(&conn, &globals)?,
            ))
        })
        .transpose()?;
    let mut windows = ActiveWindows(Vec::new());
    #[cfg(feature = "gallery-probe")]
    if let (Some(desktop), Some(initial)) = (&mut desktop, initial) {
        for frame in initial {
            windows.push(desktop.open_next(&comp, &shell, &q, frame)?);
        }
    }
    #[cfg(feature = "shell-fixtures")]
    if !GALLERY {
        windows.push(Toplevel::open(
            0,
            &comp,
            &shell,
            TITLE,
            "org.pixelui.native-shell-probe",
            &q,
            contents(TITLE)?,
        )?);
        if pair {
            windows.push(Toplevel::open(
                1,
                &comp,
                &shell,
                PEER_TITLE,
                "org.pixelui.native-shell-peer",
                &q,
                contents(PEER_TITLE)?,
            )?);
        }
    }

    let mut outputs = Vec::new();
    let mut seat: Option<wl_seat::WlSeat> = None;
    #[cfg(feature = "gallery-probe")]
    let mut seat_global = None;
    for global in globals.contents().clone_list() {
        match global.interface.as_str() {
            "wl_output" if global.version >= 2 => outputs.push(Output {
                proxy: globals.registry().bind(global.name, 2, &q, ()),
                scale: 1,
                pending: 1,
            }),
            "wl_seat" if seat.is_none() && global.version >= 5 => {
                seat = Some(globals.registry().bind(global.name, 5, &q, ()));
                #[cfg(feature = "gallery-probe")]
                {
                    seat_global = Some(global.name);
                }
            }
            _ => (),
        }
    }
    let mut state = State {
        windows,
        shm,
        outputs,
        pointer: None,
        pointer_window: None,
        keyboard: None,
        keyboard_window: None,
        keymap: None,
        #[cfg(all(feature = "text-v3-probe", feature = "shell-fixtures"))]
        ime: None,
        #[cfg(feature = "widget-probe")]
        widget_ime: None,
        #[cfg(feature = "gallery-probe")]
        gallery: desktop,
        #[cfg(feature = "gallery-probe")]
        deferred: None,
        #[cfg(feature = "gallery-probe")]
        seat_global,
        failure: Ok(()),
    };
    #[cfg(feature = "text-v3-probe")]
    if use_text_input {
        let seat = seat
            .as_ref()
            .ok_or("Wayland text input requires a native seat")?;
        let manager: std::result::Result<zwp_text_input_manager_v3::ZwpTextInputManagerV3, _> =
            globals.bind(&q, 1..=1, ());
        match manager {
            Ok(manager) => {
                let object = manager.get_text_input(seat, &q, ());
                #[cfg(feature = "widget-probe")]
                if widget {
                    state.widget_ime = Some(crate::wayland_ime::WidgetNative::new(
                        #[cfg(feature = "shell-fixtures")]
                        object.clone(),
                        #[cfg(not(feature = "shell-fixtures"))]
                        object,
                        #[cfg(feature = "shell-fixtures")]
                        !gallery_mode,
                    ));
                }
                #[cfg(feature = "shell-fixtures")]
                if !widget {
                    state.ime = Some(crate::wayland_ime::Native::new(object)?);
                }
                manager.destroy();
            }
            Err(error) if !gallery_mode => return Err(error.into()),
            Err(_) => (),
        }
    }
    #[cfg(feature = "gallery-probe")]
    let mut deadline = None;
    #[cfg(feature = "gallery-ax-probe")]
    let mut mailbox = gallery_mode
        .then(crate::gallery_ax::Mailbox::new)
        .transpose()?;
    #[cfg(feature = "gallery-probe")]
    let dispatch = |state: &mut State, pull_drops: bool| -> Result<()> {
        let Some(desktop) = &mut state.gallery else {
            return Ok(());
        };
        if !pull_drops
            && !state
                .windows
                .0
                .iter_mut()
                .filter_map(|window| window.frame.widget_mut())
                .any(|frame| frame.has_pending_desktop_event())
        {
            return Ok(());
        }
        desktop.dispatch(
            gallery::Display {
                connection: &conn,
                #[cfg(feature = "gallery-gio-chooser-probe")]
                globals: &globals,
            },
            &comp,
            &shell,
            &q,
            &mut state.windows,
            gallery::DispatchScope {
                focus: state.keyboard_window,
                pull_drops,
            },
        )?;
        #[cfg(feature = "widget-probe")]
        if let Some(id) = state.widget_ime.as_ref().and_then(|ime| ime.entered()) {
            state.refresh_widget(id);
        }
        Ok(())
    };
    #[cfg(feature = "gallery-probe")]
    let mut turn = Vec::new();
    while !state.windows.0.is_empty() {
        #[cfg(feature = "gallery-ax-probe")]
        let mut ax_message = None;
        #[cfg(feature = "gallery-ax-probe")]
        if let Some(mailbox) = mailbox.as_mut() {
            while let Some((id, message)) = mailbox.take()? {
                if let Some(window) = state
                    .windows
                    .0
                    .iter()
                    .find(|window| window.ax.as_ref().is_some_and(|ax| ax.id == id))
                {
                    ax_message = Some((window.id, message));
                    break;
                }
            }
        }
        #[cfg(feature = "gallery-ax-probe")]
        let needs_display = ax_message.is_none();
        #[cfg(all(feature = "gallery-probe", not(feature = "gallery-ax-probe")))]
        let needs_display = true;
        #[cfg(feature = "gallery-probe")]
        if needs_display {
            // The Wayland client dispatches a whole queue at once. Keep the
            // decoded events in that order, then make each app edit atomic with
            // its desktop callback before a later native event can change it.
            if gallery_mode {
                state.deferred = Some(std::mem::take(&mut turn));
            }
            gallery::wait_frame(
                &conn,
                &mut queue,
                &mut state,
                deadline,
                #[cfg(feature = "gallery-ax-probe")]
                mailbox.as_ref().map(crate::gallery_ax::Mailbox::fd),
            )?;
            if let Some(decoded) = state.deferred.take() {
                turn = decoded;
                for event in turn.drain(..) {
                    event(&mut state, &conn, &q);
                    std::mem::replace(&mut state.failure, Ok(()))?;
                    dispatch(&mut state, false)?;
                }
            }
        }
        #[cfg(not(feature = "gallery-probe"))]
        queue.blocking_dispatch(&mut state)?;
        std::mem::replace(&mut state.failure, Ok(()))?;
        #[cfg(feature = "gallery-ax-probe")]
        let mut ax_initial = None;
        #[cfg(feature = "gallery-ax-probe")]
        if let Some((id, message)) = ax_message {
            match message {
                crate::gallery_ax::Event::Snapshot => ax_initial = Some(id),
                crate::gallery_ax::Event::Action(request) => {
                    if let Some(frame) = state
                        .windows
                        .get_mut(id)
                        .and_then(|window| window.frame.widget_mut())
                    {
                        frame.accessibility_action(request);
                    }
                }
            }
        }
        #[cfg(feature = "gallery-probe")]
        dispatch(&mut state, true)?;
        #[cfg(feature = "gallery-probe")]
        {
            let now = std::time::Instant::now();
            deadline = state
                .windows
                .0
                .iter_mut()
                .filter_map(|window| {
                    window
                        .frame
                        .widget_mut()
                        .and_then(|frame| frame.tick(now, window.configured).0)
                })
                .min();
        }
        for window in &mut state.windows.0 {
            #[cfg(feature = "gallery-ax-probe")]
            if window.configured
                && window.ax.is_none()
                && let Some(mailbox) = mailbox.as_mut()
            {
                window.ax = Some(mailbox.attach());
            }
            #[cfg(feature = "gallery-ax-probe")]
            let initial = ax_initial == Some(window.id);
            window.present(
                &state.outputs,
                &state.shm,
                #[cfg(feature = "gallery-ax-probe")]
                initial,
            )?;
        }
        #[cfg(feature = "widget-probe")]
        if let Some(id) = state.widget_ime.as_ref().and_then(|ime| ime.entered()) {
            state.refresh_widget(id);
        }
    }
    #[cfg(all(feature = "text-v3-probe", feature = "shell-fixtures"))]
    drop(state.ime.take());
    #[cfg(feature = "widget-probe")]
    drop(state.widget_ime.take());
    requests::destroy_shell(&shell);
    conn.flush()?;
    Ok(())
}
