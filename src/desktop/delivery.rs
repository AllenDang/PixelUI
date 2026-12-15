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
    pub(super) fn dispatch_widget(
        &mut self,
        callback: &mut WidgetCallback,
    ) -> Result<bool, SceneAppError> {
        if let Some(state) = &mut self.widgets
            && let Some(event) = state.pending.take()
        {
            callback(event, &mut self.model.scene, &mut state.widgets)
                .map_err(SceneAppError::Widget)?;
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
        choose: impl FnOnce(&Self, FileDialog) -> (FileChoice, bool),
    ) -> Result<bool, SceneAppError> {
        let scene = &mut self.model.scene;
        let state = self.widgets.as_mut().expect("desktop widget panel");
        let Some(event) = state.desktop_event(scene, self.file_event.take(), access) else {
            return Ok(false);
        };
        callback(event, scene, &mut state.widgets, access).map_err(SceneAppError::Desktop)?;
        if let Some((id, request)) = access.dialog.take() {
            // Reset capture/modifiers before the platform's nested modal loop.
            // Never invoke application callbacks inside that loop.
            self.modifiers = ModifiersState::empty();
            self.apply_input(Input::WindowFocused { focused: false })?;
            let (choice, focused) = choose(self, request);
            self.apply_input(Input::WindowFocused { focused })?;
            access.can_request = false;
            callback(
                DesktopEvent::DialogComplete { id, choice },
                &mut self.model.scene,
                &mut self.widgets.as_mut().expect("desktop widget panel").widgets,
                access,
            )
            .map_err(SceneAppError::Desktop)?;
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests;
