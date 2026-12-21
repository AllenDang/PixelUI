//! CPU frame preparation, damaged-region submit, and raster reclamation.

use super::*;

impl Panel {
    #[cfg(feature = "widgets")]
    pub(super) fn frame_pending(&self) -> bool {
        self.model.scene.frame_pending()
            || self
                .widgets
                .as_ref()
                .is_some_and(|state| state.widgets.layout_bindings_changed())
    }

    pub(super) fn present(&mut self) -> Result<(), SceneAppError> {
        let window = self
            .native
            .as_ref()
            .expect("drawing requires a surface")
            .window();
        let size = window.inner_size();
        let extent = ExtentPx {
            width: size.width,
            height: size.height,
        };
        let viewport = extent.bounds().map_err(SceneAppError::Raster)?;
        let (Some(width), Some(height)) =
            (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
        else {
            self.damage.invalidate();
            self.arrangement = None;
            self.model
                .scene
                .set_viewport(viewport)
                .map_err(SceneAppError::Scene)?;
            #[cfg(feature = "widgets")]
            if let Some(state) = &mut self.widgets {
                state.widgets.reconcile_overlay(&mut self.model.scene);
                state.widgets.reconcile_input_owners(&mut self.model.scene);
            }
            return Ok(());
        };
        let scale = window.scale_factor();
        arrange_frame(
            &mut self.model,
            &mut self.arrangement,
            #[cfg(feature = "widgets")]
            self.widgets.as_mut(),
            extent,
            viewport,
            scale,
        )?;
        #[cfg(feature = "widgets")]
        if let Some(state) = &mut self.widgets {
            // A resize or modal change may reach paint before about_to_wait.
            state.widgets.toast_tick(
                &mut self.model.scene,
                scale,
                std::time::Instant::now(),
                !state.occluded,
                self.input.focused(),
                self.input.pointer(),
            );
            state.widgets.reconcile_input_owners(&mut self.model.scene);
        }
        #[cfg(feature = "text-widgets")]
        self.sync_text_focus();
        #[cfg(feature = "perf-tools")]
        let diag_frame = pan_v1::before_frame(self, extent)?;
        let surface = self.native.as_mut().expect("drawing requires a surface");
        let length = (size.width as usize)
            .checked_mul(size.height as usize)
            .ok_or(SceneAppError::FrameAllocation)?;
        if self.extent != Some(extent) {
            surface.resize(width, height)?;
            self.damage.invalidate();
            self.painted_scale = None;
            self.extent = Some(extent);
        }
        surface.window().pre_present_notify();
        #[cfg(feature = "accessibility")]
        if (self.ax_dirty || self.model.scene.has_damage())
            && let Some(adapter) = &mut self.ax
            && let Some(state) = &self.widgets
        {
            self.ax_dirty = false;
            adapter.update_if_active(|| {
                state.widgets.ax_project(
                    &mut self.model.scene,
                    &self.model.options.title,
                    viewport,
                    scale,
                )
            });
        }
        let Some(mut buffer) = surface.acquire()? else {
            return Ok(()); // Hidden or busy: the scene's damage is still pending.
        };
        let stride = buffer.stride();
        let bgra = buffer.uses_bgra();
        let age = buffer.age();
        // AppKit's current presenter always acquires a fresh, exclusively borrowed buffer.
        // Paint it directly to avoid a second large resident frame. On platforms with aged
        // buffers keep the incremental CPU frame and repair only the required native area.
        let direct = cfg!(target_os = "macos") && age == 0 && !bgra;
        let scene_damage = self.model.scene.take_damage();
        let change = if self.painted_scale == Some(scale) {
            scene_damage
        } else {
            Some(viewport)
        };
        let plan = self
            .damage
            .plan(extent, age, change)
            .map_err(SceneAppError::Raster)?;
        #[cfg(feature = "perf-tools")]
        let started = self.benchmark.as_ref().map(|_| std::time::Instant::now());
        #[cfg(feature = "perf-tools")]
        let painted;
        if bgra {
            // These are the compositor's pixels, not a second CPU backing frame. Outside
            // the repair area they are already flattened; don't blend into them again.
            if let Some(area) = plan.repaint() {
                let mut canvas =
                    Canvas::new_native_region(buffer.words_mut(), extent, stride, area)
                        .map_err(SceneAppError::Raster)?;
                paint_canvas(
                    &mut self.model.scene,
                    &mut canvas,
                    area,
                    #[cfg(feature = "widgets")]
                    self.widgets.as_mut().map(|widgets| (widgets, scale)),
                )?;
                canvas.finish_native_bgra(self.model.background);
            }
            #[cfg(feature = "perf-tools")]
            {
                painted = started.map(|_| std::time::Instant::now());
            }
        } else if direct {
            self.pixels = Vec::new();
            self.painted_scale = None;
            let mut canvas = Canvas::new_native_words(buffer.words_mut(), extent, stride)
                .map_err(SceneAppError::Raster)?;
            let restored = self
                .direct_cache
                .restore(&mut canvas, viewport, scale, scene_damage);
            let areas = restored
                .as_ref()
                .map_or(std::slice::from_ref(&viewport), |areas| areas.as_slice());
            for &area in areas {
                if area.intersect(viewport).is_some() {
                    paint_canvas(
                        &mut self.model.scene,
                        &mut canvas,
                        area,
                        #[cfg(feature = "widgets")]
                        self.widgets.as_mut().map(|widgets| (widgets, scale)),
                    )?;
                }
            }
            if restored.is_none() {
                self.direct_cache
                    .remember(&canvas, viewport, scale, scene_damage);
            }
            #[cfg(feature = "perf-tools")]
            {
                painted = started.map(|_| std::time::Instant::now());
            }
            canvas.finish_native_words(self.model.background);
        } else {
            self.direct_cache.release();
            resize_cpu_pixels(&mut self.pixels, length)?;
            if let Some(area) = change {
                repaint_pixels(
                    &mut self.model.scene,
                    &mut self.pixels,
                    extent,
                    area,
                    #[cfg(feature = "widgets")]
                    self.widgets.as_mut().map(|widgets| (widgets, scale)),
                )?;
                self.painted_scale = Some(scale);
            }
            #[cfg(feature = "perf-tools")]
            {
                painted = started.map(|_| std::time::Instant::now());
            }
            if let Some(area) = plan.repaint() {
                Canvas::new(&mut self.pixels, extent, stride)
                    .map_err(SceneAppError::Raster)?
                    .write_xrgb(area, self.model.background, buffer.words_mut(), stride)
                    .map_err(SceneAppError::Raster)?;
            }
        }
        #[cfg(feature = "perf-tools")]
        if let Some(benchmark) = &mut self.benchmark {
            benchmark.compare_presented(diag_frame, buffer.words(), stride, bgra)?;
        }
        #[cfg(feature = "perf-tools")]
        let submit = started.map(|_| std::time::Instant::now());
        // In softbuffer's supported desktop backends, present() either
        // forwards a full-size damage rectangle or ignores damage. Use one
        // submit path on those targets, even when no CPU repair was needed.
        let full_submit = cfg!(any(
            target_os = "linux",
            target_os = "macos",
            target_os = "windows"
        ))
        .then_some(viewport);
        buffer.submit(plan.repaint().or(full_submit), scale)?;
        #[cfg(all(feature = "perf-tools", target_os = "macos"))]
        footprint::submitted(extent, scale);
        #[cfg(feature = "perf-tools")]
        if let (Some(bench), Some(started), Some(painted), Some(submit)) =
            (&mut self.benchmark, started, painted, submit)
        {
            bench.submitted(
                diag_frame,
                painted - started,
                submit - painted,
                submit,
                std::time::Instant::now(),
            );
        }
        plan.confirm();
        if bgra {
            self.painted_scale = Some(scale);
        }
        #[cfg(target_os = "macos")]
        {
            self.raster_idle_at = (bgra || length >= BIG_RASTER_PIXELS)
                .then(|| std::time::Instant::now() + RASTER_IDLE_DELAY);
        }
        Ok(())
    }

    pub(super) fn release_raster_storage(&mut self) {
        self.pixels = Vec::new();
        self.direct_cache.release();
        self.painted_scale = None;
        #[cfg(target_os = "macos")]
        {
            self.raster_idle_at = None;
            #[cfg(feature = "widgets")]
            if let Some(text) = self.widgets.as_mut().and_then(|state| state.text.as_mut()) {
                text.trim_raster_cache();
            }
        }
    }

    #[cfg(target_os = "macos")]
    pub(super) fn reclaim_quiet_raster(
        &mut self,
        now: std::time::Instant,
    ) -> Option<std::time::Instant> {
        let deadline = self.raster_idle_at?;
        if now < deadline {
            return Some(deadline);
        }
        // The displayed frame stays on the layer. Release unused presentation surfaces
        // and local scratch without submitting another frame.
        if let Some(surface) = &mut self.native {
            surface.release_spares();
        }
        #[cfg(feature = "perf-tools")]
        if self.benchmark.is_some() {
            println!(
                "idle_cache_reclaim,{}",
                self.pixels.capacity() * std::mem::size_of::<Pixel>()
                    + self.direct_cache.resident_bytes()
            );
        }
        self.release_raster_storage();
        None
    }
}

pub(super) const BIG_RASTER_PIXELS: usize = 4 * 1024 * 1024 / std::mem::size_of::<Pixel>();
#[cfg(target_os = "macos")]
pub(super) const RASTER_IDLE_DELAY: std::time::Duration = std::time::Duration::from_secs(3);

pub(super) fn arrange_frame(
    model: &mut SceneWindow,
    arrangement: &mut Option<(ExtentPx, Scale)>,
    #[cfg(feature = "widgets")] mut widgets: Option<&mut WidgetPanel>,
    extent: ExtentPx,
    viewport: RectPx,
    factor: f64,
) -> Result<(), SceneAppError> {
    #[cfg(feature = "widgets")]
    if let Some(state) = widgets.as_deref_mut() {
        state
            .widgets
            .verify_runtime_layout(&model.scene)
            .map_err(SceneAppError::Widget)?;
    }
    model.scene.reflow(|scene| -> Result<(), SceneAppError> {
        if let Some(layout) = &model.layout {
            let scale = Scale::new(factor).map_err(SceneAppError::Layout)?;
            if *arrangement != Some((extent, scale)) || layout.needs_arrangement() {
                let logical = scale.logical_size(extent).map_err(SceneAppError::Layout)?;
                let mut placements = layout
                    .arrange(logical, scale)
                    .map_err(SceneAppError::Layout)?;
                // A missing leaf was removed after the layout passed preflight.
                placements.retain(|item| scene.contains_node(item.node));
                scene
                    .apply_arrangement(
                        viewport,
                        placements.into_iter().map(|item| (item.node, item.bounds)),
                    )
                    .map_err(SceneAppError::Scene)?;
                *arrangement = Some((extent, scale));
            }
        } else {
            scene.set_viewport(viewport).map_err(SceneAppError::Scene)?;
        }
        #[cfg(feature = "widgets")]
        if let Some(state) = widgets.as_deref_mut() {
            state
                .widgets
                .reflow_overlays(scene, factor)
                .map_err(SceneAppError::Widget)?;
        }
        Ok(())
    })?;
    #[cfg(feature = "widgets")]
    if let Some(state) = widgets {
        model.scene.finish_layout();
        state.widgets.reconcile_overlay(&mut model.scene);
    }
    Ok(())
}

pub(super) fn resize_cpu_pixels(
    pixels: &mut Vec<Pixel>,
    length: usize,
) -> Result<(), SceneAppError> {
    if pixels.capacity().saturating_sub(length) >= BIG_RASTER_PIXELS
        && length <= pixels.capacity() / 2
    {
        // A large shrink will require a full paint for the new extent anyway. Drop
        // instead of copying the old pixels into a smaller allocation.
        *pixels = Vec::new();
    }
    pixels
        .try_reserve_exact(length.saturating_sub(pixels.len()))
        .map_err(|_| SceneAppError::FrameAllocation)?;
    pixels.resize(length, Pixel::TRANSPARENT);
    Ok(())
}

pub(super) fn repaint_pixels(
    scene: &mut Scene,
    pixels: &mut [Pixel],
    extent: ExtentPx,
    area: RectPx,
    #[cfg(feature = "widgets")] widgets: Option<(&mut WidgetPanel, f64)>,
) -> Result<(), SceneAppError> {
    let mut canvas =
        Canvas::new(&mut *pixels, extent, extent.width as usize).map_err(SceneAppError::Raster)?;
    canvas.clear(area);
    paint_canvas(
        scene,
        &mut canvas,
        area,
        #[cfg(feature = "widgets")]
        widgets,
    )
}

pub(super) fn paint_canvas(
    scene: &mut Scene,
    canvas: &mut Canvas<'_>,
    area: RectPx,
    #[cfg(feature = "widgets")] mut widgets: Option<(&mut WidgetPanel, f64)>,
) -> Result<(), SceneAppError> {
    let focused = scene.focus();
    for item in scene.paint_commands() {
        let Some(clip) = area.intersect(item.bounds) else {
            continue;
        };
        canvas.fill(clip, item.color);
        let is_focused = focused == Some(item.node);
        #[cfg(feature = "widgets")]
        if let Some((state, scale)) = &mut widgets {
            state
                .widgets
                .paint(
                    item,
                    clip,
                    *scale,
                    canvas,
                    state.text.get_or_insert_with(TextPainter::new),
                    is_focused,
                )
                .map_err(SceneAppError::Widget)?;
            if is_focused {
                let focus_bounds = state
                    .widgets
                    .range_handle_geometry(item.node, item.layout_bounds, *scale)
                    .map_or(item.layout_bounds, |(grip, _, _)| grip);
                state
                    .widgets
                    .paint_focus(canvas, focus_bounds, clip, *scale);
            }
            continue;
        }
        if is_focused {
            focus_outline(canvas, item.layout_bounds, clip);
        }
    }
    Ok(())
}

fn focus_outline(canvas: &mut Canvas<'_>, bounds: RectPx, clip: RectPx) {
    let color = Rgba {
        red: 250,
        green: 250,
        blue: 250,
        alpha: 255,
    };
    for edge in [
        RectPx {
            bottom: bounds.top + 1,
            ..bounds
        },
        RectPx {
            top: bounds.bottom - 1,
            ..bounds
        },
        RectPx {
            right: bounds.left + 1,
            ..bounds
        },
        RectPx {
            left: bounds.right - 1,
            ..bounds
        },
    ] {
        if let Some(edge) = edge.intersect(clip) {
            canvas.fill(edge, color);
        }
    }
}
