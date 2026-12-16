//! Widget descriptions, validated values, and errors shared by the retained registry.

use super::*;

/// A determinate progress value in application-defined units, with `completed <= total`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub completed: u32,
    pub total: u32,
}

impl Progress {
    pub(super) fn validate(self) -> Result<(), WidgetError> {
        if self.total == 0 || self.completed > self.total {
            Err(WidgetError::InvalidProgress)
        } else {
            Ok(())
        }
    }
}

/// A static status classification, separate from its application-supplied text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusKind {
    Info,
    Success,
    Warning,
    Error,
    Empty,
}

/// A retained group panel; child geometry and interaction come from ordinary scene nodes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupKind {
    Form,
    Section,
    TabStrip,
    TabPage,
    Toolbar,
}

pub enum Widget {
    Label {
        text: String,
    },
    Tooltip {
        text: String,
    },
    /// Horizontal pixel rule. Bind to a noninteractive node.
    Separator,
    Group {
        label: String,
        kind: GroupKind,
    },
    Image(Image),
    List(List),
    VirtualGrid(Box<VirtualGrid>),
    ScrollArea(Box<ScrollArea>),
    Table(Box<TableView>),
    Outline(Box<OutlineView>),
    Splitter(Splitter),
    PixelCanvas(PixelCanvas),
    Overlay(OverlayKind),
    /// Another view of the same button, check, toggle, or radio command.
    CommandItem {
        id: ControlId,
    },
    Progress {
        label: String,
        value: Progress,
    },
    Spinner {
        label: String,
    },
    Status {
        label: String,
        kind: StatusKind,
    },
    Swatch {
        label: String,
        color: Rgba,
    },
    #[cfg(feature = "text-widgets")]
    TextField(Box<TextField>),
    Control {
        id: ControlId,
        spec: ControlSpec,
        label: String,
        skin: Option<Skin>,
    },
}

#[derive(Debug)]
pub enum WidgetError {
    UnknownNode {
        node: NodeId,
    },
    /// A node was bound twice or is claimed by two measured geometry writers.
    DuplicateNode {
        node: NodeId,
    },
    InvalidImage,
    InvalidLabel,
    NotLabeled {
        node: NodeId,
    },
    InvalidTheme,
    InvalidList,
    InvalidTableGeometry,
    InvalidGrid,
    InvalidSplitter {
        node: NodeId,
    },
    InvalidScrollArea {
        node: NodeId,
    },
    InvalidSplitShare,
    InvalidPages,
    UnknownPage {
        page: PageId,
    },
    WrongPageMode,
    FullPageHistory,
    InvalidDropdown {
        trigger: ControlId,
    },
    InvalidZoom,
    InvalidProgress,
    InvalidPicker,
    #[cfg(feature = "text-widgets")]
    InvalidSelect,
    NotProgress {
        node: NodeId,
    },
    NotSwatch {
        node: NodeId,
    },
    NotOverlay {
        node: NodeId,
    },
    NotCanvas {
        node: NodeId,
    },
    OverlayBusy,
    IncompatibleProperty {
        node: NodeId,
    },
    InvalidOverlayLayout {
        node: NodeId,
    },
    InvalidTooltip {
        node: NodeId,
    },
    InvalidCommand {
        id: ControlId,
    },
    InvalidToolbar {
        node: NodeId,
    },
    Scene(crate::scene::SceneError),
    Raster(RasterError),
    Control(ControlError),
    #[cfg(feature = "text-widgets")]
    NotTextField {
        node: NodeId,
    },
    #[cfg(feature = "text-widgets")]
    InvalidSearchSuggestions {
        field: NodeId,
        list: NodeId,
    },
    #[cfg(feature = "text-widgets")]
    Text(crate::text::TextError),
}

impl fmt::Display for WidgetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for WidgetError {}

impl From<RasterError> for WidgetError {
    fn from(error: RasterError) -> Self {
        Self::Raster(error)
    }
}

impl From<ControlError> for WidgetError {
    fn from(error: ControlError) -> Self {
        Self::Control(error)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WidgetEvent {
    pub node: NodeId,
    pub control: ControlId,
    pub change: ControlChange,
}

impl From<crate::scene::SceneError> for WidgetError {
    fn from(error: crate::scene::SceneError) -> Self {
        Self::Scene(error)
    }
}
