//! Window-local semantic callback delivery, separate from native selection and presentation.

use super::*;

/// Adapter used only by the legacy `run_widget_windows` callback.
pub(super) fn control_only(
    mut on_event: impl FnMut(WidgetEvent),
) -> impl FnMut(WidgetMessage, &mut Scene, &mut Widgets) -> Result<(), WidgetError> {
    move |message, _, _| {
        if let WidgetMessage::Control(event) = message {
            on_event(event);
        }
        Ok(())
    }
}

impl Panel {
    pub(super) fn reconcile_model_input(&mut self) {
        if let Some(state) = &mut self.widgets {
            state.widgets.reconcile_input_owners(&mut self.model.scene);
        }
        #[cfg(feature = "text-widgets")]
        self.sync_text_focus();
    }

    #[cfg(feature = "accessibility")]
    pub(super) fn apply_ax_action(&mut self, request: accesskit::ActionRequest, scale: f64) {
        if let Some(state) = &mut self.widgets
            && let Some(event) = state
                .widgets
                .ax_action(&mut self.model.scene, request, scale)
        {
            state.pending = Some(event);
        }
        self.reconcile_model_input();
    }

    pub(super) fn dispatch_widget(
        &mut self,
        callback: &mut WidgetCallback,
    ) -> Result<bool, SceneAppError> {
        if let Some(state) = &mut self.widgets
            && let Some(event) = state.pending.take()
        {
            callback(event, &mut self.model.scene, &mut state.widgets)
                .map_err(SceneAppError::Widget)?;
            self.reconcile_model_input();
            Ok(true)
        } else {
            Ok(false)
        }
    }

    #[cfg(feature = "desktop-services")]
    pub(super) fn dispatch_desktop(
        &mut self,
        callback: &mut DesktopCallback,
        access: &mut DesktopAccess<'_>,
        complete: Option<(DialogId, FileChoice)>,
    ) -> Result<bool, SceneAppError> {
        access.can_request = complete.is_none() && self.file_picker.is_none();
        let scene = &mut self.model.scene;
        let state = self.widgets.as_mut().expect("desktop widget panel");
        let event = match complete {
            Some((id, choice)) => Some(DesktopEvent::DialogComplete { id, choice }),
            // The ordinary host settles asynchronous cuts after the input batch.
            None => state.desktop_event(scene, self.file_event.take(), access, false),
        };
        let Some(event) = event else {
            return Ok(false);
        };
        callback(event, scene, &mut state.widgets, access).map_err(SceneAppError::Desktop)?;
        self.reconcile_model_input();
        Ok(true)
    }
}

#[cfg(test)]
mod tests;
