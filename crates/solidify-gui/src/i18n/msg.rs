// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Every piece of text the window shows, by name.
//!
//! This enum is the single list of messages. Each language provides one
//! exhaustive `match` over it, so a message that is missing in a language is a
//! compile error. The documentation of a variant is its English text, where
//! `{0}`, `{1}`... stand for the values filled in when the text is shown.

/// A message of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Msg {
    /// "mesh to CAD converter"
    Subtitle,
    /// "Language"
    Language,
    /// "File"
    MenuFile,
    /// "Import..."
    MenuImport,
    /// "Settings"
    MenuSettings,
    /// "Theme"
    MenuTheme,
    /// "Light mode"
    ThemeLight,
    /// "Dark mode"
    ThemeDark,
    /// "PC mode" (the look follows the computer's setting)
    ThemeSystem,
    /// "Surfaces"
    MenuSurfaces,
    /// "Recognise and align shapes" (the shapes are found, then made parallel,
    /// perpendicular, coaxial and equal in radius where the numbers allow it)
    SurfacesAligned,
    /// "Recognise shapes" (flat faces and cylinders become real faces)
    SurfacesShapes,
    /// "Merge flat faces"
    SurfacesMerge,
    /// "One face per triangle"
    SurfacesTriangles,
    /// "Reset settings..."
    MenuReset,
    /// "Reset settings" (the title of the card that asks, and the button that confirms)
    ResetTitle,
    /// "Go back to the defaults (dark look, English) and forget the recent files?"
    ResetQuestion,
    /// "Open Recent"
    MenuRecent,
    /// "No recent files"
    RecentEmpty,
    /// "Clear menu"
    ClearRecent,
    /// "Export as {0}..."
    MenuExport,
    /// "Show in folder"
    MenuShowInFolder,
    /// "Reveal in Finder": the same menu entry on a Mac, in the words that macOS itself
    /// uses in each language
    MenuRevealInFinder,
    /// "Close model"
    MenuClose,
    /// "Exit"
    MenuExit,
    /// "Flat faces: {0}"
    FlatFaces,
    /// "Curved faces: {0}" (cylinders, cones, tori and spheres)
    CurvedFaces,
    /// "Solids: {0}. Voids: {1}." (the result card of a model that has cavities)
    SolidsVoids,
    /// "Deviation: up to {0}, mean {1}" (how far the faces are from the vertices of the
    /// model: two lengths with their unit)
    Deviation,
    /// "Help"
    Help,
    /// "Drop a {0} file here"
    DropFileHere,
    /// "or click to browse"
    OrClickToBrowse,
    /// "click to choose another file"
    ClickToChooseAnother,
    /// "Choose a model"
    ChooseModelTitle,
    /// "OUTPUT"
    Output,
    /// "Some files have no unit (an STL, for instance): say what their numbers mean. A file
    /// that declares its unit, such as a 3MF, sets it for you. The numbers are never scaled;
    /// the unit only tells the CAD tool how to read them."
    UnitsHelp,
    /// "Units"
    Units,
    /// "Millimetres is the default."
    UnitsDefault,
    /// "STEP is the standard format for exchanging CAD models: programs such as Fusion, SolidWorks or FreeCAD can open it."
    HelpStep,
    /// "micrometres"
    UnitMicrometres,
    /// "millimetres"
    UnitMillimetres,
    /// "centimetres"
    UnitCentimetres,
    /// "metres"
    UnitMetres,
    /// "inches"
    UnitInches,
    /// "feet"
    UnitFeet,
    /// "You choose where to save the file when you press Convert."
    ChooseWhereToSave,
    /// "`{0}` is a folder: drop a model file instead."
    NoticeFolder,
    /// "`{0}` is not a supported input file (supported: {1})"
    NoticeUnsupported,
    /// "There is no file dialog on this computer. Install xdg-desktop-portal or
    /// zenity, or start the program with the model's path." (Linux: the desktop
    /// portal and `zenity` are what shows the dialogs)
    NoticeNoOpenDialog,
    /// "There is no save dialog on this computer (install xdg-desktop-portal or
    /// zenity): the result is saved next to the model."
    NoticeNoSaveDialog,
    /// "Reading and checking the model..."
    ReadingModel,
    /// "Cannot access {0}: {1}"
    ErrCannotAccess,
    /// "This is not a valid {0} file: {1}" ({0} is the name of the format, {1} what is
    /// wrong with the file, in English)
    ErrInvalidFile,
    /// "This {0} file holds several objects (found: {1}). Solidify converts one object per
    /// file for now: several objects are not supported yet."
    ErrSeveralObjects,
    /// "This {0} file uses something Solidify cannot read yet: {1}" ({1} says what, in
    /// English)
    ErrUnsupportedFeature,
    /// "This model cannot be exported as a solid yet:"
    ErrUnsuitable,
    /// "{0} already exists"
    ErrOutputExists,
    /// "The output would overwrite the input file {0}"
    ErrOutputIsInput,
    /// "The background task stopped unexpectedly."
    ErrWorkerStopped,
    /// "Models: {0}" (the number of rows of the queue of models)
    QueueTitle,
    /// "waiting" (a model of the queue that has not started)
    QueueWaiting,
    /// "converting..." (a model of the queue that a worker has)
    QueueConverting,
    /// "Done. Faces: {0}. Deviation: up to {1}." (a model of the queue that was converted: its faces and
    /// how far they are from the vertices, a length with its unit)
    QueueDone,
    /// "Done. Faces: {0}. Voids: {1}. Deviation: up to {2}." (a model of the queue that has cavities)
    QueueDoneVoids,
    /// "Refused: {0}" ({0} is why a model of the queue was not converted)
    QueueRefused,
    /// "Not converted: {0}" ({0} says that its result exists)
    QueueNotConverted,
    /// "cancelled" (a model of the queue that was never started)
    QueueCancelled,
    /// "not a supported model file (supported: {0})" ({0} lists the input formats)
    QueueNotAModel,
    /// "Convert all"
    QueueConvertAll,
    /// "Cancel" (the queue, and the card that asks before the settings are reset)
    QueueCancel,
    /// "Cancelling..." (the files being converted are finished first)
    QueueCancelling,
    /// "Close" (the queue)
    QueueClose,
    /// "Done: {0} of {1}"
    QueueProgress,
    /// "RESULTS" (a heading: where the results go)
    QueueResults,
    /// "Next to each model"
    QueueNextToModels,
    /// "In a folder"
    QueueInFolder,
    /// "Choose folder..."
    QueueChooseFolder,
    /// "Replace results that exist"
    QueueReplace,
    /// "A file that declares its unit keeps it."
    QueueUnitsKeep,
    /// "Converted: {0}. Refused: {1}. Not converted: {2}."
    QueueSummary,
    /// "Choose the folder for the results"
    QueueFolderDialogTitle,
    /// "No model files in `{0}`. Models in its subfolders are not taken: drop those folders
    /// too."
    NoticeNoModels,
    /// "There is no folder dialog on this computer (install xdg-desktop-portal or
    /// zenity): the results are saved next to the models."
    NoticeNoFolderDialog,
    /// "You can also drop several files or a folder."
    DropSeveralHint,
    /// "Binary STL"
    BinaryStl,
    /// "ASCII STL"
    AsciiStl,
    /// "Triangles"
    RowTriangles,
    /// "Vertices"
    RowVertices,
    /// "Bounding box"
    RowBoundingBox,
    /// "Surface area"
    RowSurfaceArea,
    /// "Volume"
    RowVolume,
    /// "Shells"
    RowShells,
    /// "Watertight"
    RowWatertight,
    /// "Orientation"
    RowOrientation,
    /// "yes"
    Yes,
    /// "no"
    No,
    /// "consistent"
    OrientationConsistent,
    /// "inconsistent"
    OrientationInconsistent,
    /// "the file declares no unit"
    NoUnitsNote,
    /// "unit declared by the file: {0}" ({0} is the name of the unit)
    UnitDeclaredNote,
    /// "Warning: {0}"
    WarningLine,
    /// "Note: {0}"
    NoteLine,
    /// "Valid closed solid."
    ValidClosedSolid,
    /// "Boundary edges: {0}. The surface has holes and is not watertight."
    IssueBoundaryEdges,
    /// "Non-manifold edges: {0}. Each is shared by more than two triangles."
    IssueNonManifoldEdges,
    /// "Edges with inconsistent orientation: {0}. Some triangles are flipped."
    IssueInconsistentEdges,
    /// "The normals point inward (the volume is negative)."
    IssueInverted,
    /// "Degenerate triangles (zero area): {0}."
    IssueDegenerateTriangles,
    /// "STEP export"
    StepExport,
    /// "Ready: it can be exported as a solid."
    ExportReady,
    /// "Not possible yet:"
    ExportNotYet,
    /// "Boundary edges: {0}. The surface has holes and does not enclose a volume."
    BlockBoundaryEdges,
    /// "Non-manifold edges: {0}. Each is shared by more than two triangles."
    BlockNonManifoldEdges,
    /// "Edges where neighbouring triangles face opposite ways: {0} (flipped triangles)."
    BlockInconsistentEdges,
    /// "Degenerate triangles with (almost) no area: {0}."
    BlockDegenerateTriangles,
    /// "The model has no usable triangles."
    BlockNoTriangles,
    /// "Shells facing inwards that lie inside no solid: {0} of {1}. They are neither solids nor cavities (flipped parts)."
    BlockInwardShells,
    /// "Flat shells that enclose no volume: {0} of {1}."
    BlockFlatShells,
    /// "Internal check failed: {0}"
    BlockTopology,
    /// "Bytes ignored after the last triangle: {0}."
    WarnTrailingBytes,
    /// "Every normal pointed inwards: the model was turned inside out so the solid faces outwards."
    WarnTurnedInsideOut,
    /// "Triangles that had collapsed to a line were left out: {0}."
    WarnDroppedTriangles,
    /// "Repair: corners merged to close cracks: {0}."
    WarnWeldedVertices,
    /// "Repair: triangles with no area removed: {0}."
    WarnRemovedDegenerate,
    /// "Repair: repeated triangles removed: {0}."
    WarnRemovedDuplicates,
    /// "Repair: triangles turned around to face outwards: {0}."
    WarnFlippedTriangles,
    /// "Repair: holes closed: {0}. Triangles added: {1}."
    WarnFilledHoles,
    /// "Objects that are not part of the model (supports, surfaces, helpers) were left
    /// out: {0}."
    WarnSkippedObjects,
    /// "Triangle count in the header: {0}. Triangles in the file, all read: {1}."
    WarnCountFromSize,
    /// "Convert"
    Convert,
    /// "This model cannot be exported yet: see the panel on the right."
    ConvertDisabled,
    /// "Converting..."
    Converting,
    /// "Saved {0}. Faces: {1}. Size: {2}."
    SavedTo,
    /// "Save the STEP file"
    SaveDialogTitle,
    /// "STEP files"
    StepFilesFilter,
    /// "Fit"
    Fit,
    /// "Frame the whole model (or double-click the view)"
    FitHint,
    /// "Z up"
    UpZ,
    /// "Y up"
    UpY,
    /// "Drag: rotate   Shift+drag / right-drag: pan   Wheel: zoom   Double-click: fit"
    ControlsHint,
    /// "3D preview unavailable: {0}"
    PreviewUnavailable,
    /// "it needs OpenGL 3.1 or newer."
    ProblemNeedsOpenGl,
    /// "the model is too large for the preview."
    ProblemTooLarge,
    /// "no OpenGL context."
    ProblemNoContext,
    /// "OpenGL error: {0}"
    ProblemOpenGl,
    /// "Model"
    ViewModel,
    /// "Deviation"
    ViewDeviation,
    /// "Shapes"
    ViewShapes,
    /// "Analysing the model..."
    Analysing,
    /// "The colours cannot be made: {0}"
    AnalysisFailed,
    /// "The colours cannot be drawn: {0}"
    ColoursUnavailable,
    /// "Distance from the result"
    LegendDeviation,
    /// "How far each vertex of the model is from the face that replaces it. Between vertices a curve is cut by flat triangles; that gap is not counted."
    DevHint,
    /// "Largest: {0}"
    DevLargest,
    /// "Mean: {0}"
    DevMean,
    /// "95% of vertices: up to {0}"
    DevP95,
    /// "What the faces became"
    LegendShapes,
    /// "Flat face"
    KindPlane,
    /// "Cylinder"
    KindCylinder,
    /// "Cone"
    KindCone,
    /// "Torus"
    KindTorus,
    /// "Sphere"
    KindSphere,
    /// "Free-form"
    KindFreeForm,
    /// "Not recognised"
    KindLeftover,
    /// "Triangles that no face took. Each stays a flat face of its own in the STEP file."
    LeftoverHint,
    /// "Faces"
    FacesTitle,
    /// "Worst deviation first"
    SortedWorstFirst,
    /// "Largest first"
    SortedLargestFirst,
    /// "Every triangle belongs to a recognised face."
    AllRecognised,
    /// "Showing {0} of {1}"
    ListCapped,
    /// "Largest deviation"
    RowMaxDeviation,
    /// "Mean deviation"
    RowMeanDeviation,
    /// "Radius"
    RowRadius,
    /// "Length"
    RowLength,
    /// "Axis"
    RowAxis,
    /// "Half angle"
    RowHalfAngle,
    /// "Ring radius"
    RowRingRadius,
    /// "Tube radius"
    RowTubeRadius,
    /// "Normal"
    RowNormal,
    /// "Concave"
    RowConcave,
    /// "Report a problem..."
    MenuReportProblem,
    /// "Send a request or feedback..."
    MenuSendFeedback,
    /// "About Solidify..." (the last entry of the Help menu)
    MenuAbout,
    /// "About Solidify" (the title of the card)
    AboutTitle,
    /// "Report a problem"
    FbTitleProblem,
    /// "Send a request or feedback"
    FbTitleFeedback,
    /// "Close"
    FbClose,
    /// "Problem with a model"
    FbKindProblem,
    /// "Request for a feature"
    FbKindRequest,
    /// "Other feedback"
    FbKindFeedback,
    /// "WHAT WENT WRONG"
    FbLabelProblem,
    /// "WHAT WOULD YOU LIKE SOLIDIFY TO DO?"
    FbLabelRequest,
    /// "YOUR FEEDBACK"
    FbLabelFeedback,
    /// "Any language is fine. Do not write private data: all of it is shown in the preview."
    FbAnyLanguage,
    /// "Some Japanese and Chinese characters may show as empty boxes here; the report still has the text as you typed it."
    FbBoxesHint,
    /// "Your text seems to hold a file path or an e-mail address. Check it before you send it."
    FbLooksPrivate,
    /// "Input file type"
    FbInputType,
    /// "Output file type"
    FbOutputType,
    /// "Other / not sure"
    FbTypeOther,
    /// "None (before converting)"
    FbTypeNone,
    /// "Operating system"
    FbSystem,
    /// "Looking up..."
    FbSystemLooking,
    /// "Solidify version: {0}"
    FbVersion,
    /// "Add technical details"
    FbTechnical,
    /// "Settings, the numbers of the last result and the graphics driver. All of it is in the preview."
    FbTechnicalHint,
    /// "ATTACH, IF YOU WANT"
    FbAttach,
    /// "Saved as a zip file that you add to the issue yourself."
    FbAttachHow,
    /// "The model ({0}, {1})"
    FbModel,
    /// "The result ({0}, {1})"
    FbResult,
    /// "No model is open."
    FbNoModel,
    /// "No result saved yet."
    FbNoResult,
    /// "Choose a file..."
    FbChooseFile,
    /// "Too large to attach (over {0})."
    FbTooBig,
    /// "A file is copied as it is: it may hold names and notes that the program that made it wrote."
    FbCopiedAsIs,
    /// "An issue on GitHub is public: anyone can download what you attach."
    FbPublic,
    /// "To send a model in private, write to {0}."
    FbPrivateEmail,
    /// "Solidify sends nothing by itself, but opening the issue page puts the whole text in the address: GitHub receives it as soon as the page opens, even if you never press Submit. To keep it private until you decide, use Copy report. You need a GitHub account."
    FbNothingSent,
    /// "Preview"
    FbPreview,
    /// "Back to the form"
    FbBack,
    /// "Copy report"
    FbCopy,
    /// "Save bundle..."
    FbSave,
    /// "Open the issue page"
    FbOpen,
    /// "Write what happened first."
    FbNeedText,
    /// "Tick the model or the result first."
    FbNeedTick,
    /// "Save the bundle"
    FbSaveDialogTitle,
    /// "Zip files"
    FbZipFilter,
    /// "Report copied: {0}"
    FbCopied,
    /// "Saving the bundle..."
    FbSaving,
    /// "Saved: {0} ({1})"
    FbSaved,
    /// "The bundle could not be saved: {0}"
    FbSaveFailed,
    /// "There is no dialog to choose where to save, so the bundle was saved next to the model."
    FbSavedNoDialog,
    /// "The zip is over 25 MB: GitHub will not take it. Share it another way and put the link in the issue."
    FbOverLimit,
    /// "The issue page was sent to your browser. If GitHub asks you to sign in, press the button again afterwards. If it did not open, copy the report and open this address yourself:"
    FbOpened,
    /// "The report is longer than an address can hold, so the page gets the first part. The whole report is on the clipboard: click in the text box on the page, select all and paste."
    FbCutNote,
    /// "Add the zip file by dragging it into the text box of the issue."
    FbAttachReminder,
    /// "This is everything that would leave your computer."
    FbPreviewIntro,
    /// "Title: {0}"
    FbPreviewTitle,
    /// "Address: {0} of {1} bytes"
    FbAddress,
    /// "The zip would hold: {0}"
    FbZipHolds,
    /// "- - - cut here: the address ends, the rest goes to the clipboard - - -"
    FbCutMarker,
    /// "Clear text"
    FbClear,
    /// "You reached the limit of {0} characters: what would not fit was left out."
    FbTextCut,
    /// "Some characters of your text may show as empty boxes here; the report still has the text as you typed it."
    FbBoxesAny,
    /// "Model colour" (the submenu of Settings, and the title of the card where the colour of
    /// the model is picked)
    MenuModelColour,
    /// "Choose a colour..." (opens that card)
    ModelColourChoose,
    /// "Reset to default colour" (the model has the colour of the look again)
    ModelColourReset,
}

// Only the tests walk through every message.
#[cfg(test)]
impl Msg {
    /// Every message, in declaration order.
    pub const ALL: &'static [Msg] = &[
        Msg::Subtitle,
        Msg::Language,
        Msg::MenuFile,
        Msg::MenuImport,
        Msg::MenuSettings,
        Msg::MenuTheme,
        Msg::ThemeLight,
        Msg::ThemeDark,
        Msg::ThemeSystem,
        Msg::MenuSurfaces,
        Msg::SurfacesAligned,
        Msg::SurfacesShapes,
        Msg::SurfacesMerge,
        Msg::SurfacesTriangles,
        Msg::MenuReset,
        Msg::ResetTitle,
        Msg::ResetQuestion,
        Msg::MenuRecent,
        Msg::RecentEmpty,
        Msg::ClearRecent,
        Msg::MenuExport,
        Msg::MenuShowInFolder,
        Msg::MenuRevealInFinder,
        Msg::MenuClose,
        Msg::MenuExit,
        Msg::FlatFaces,
        Msg::CurvedFaces,
        Msg::SolidsVoids,
        Msg::Deviation,
        Msg::Help,
        Msg::DropFileHere,
        Msg::OrClickToBrowse,
        Msg::ClickToChooseAnother,
        Msg::ChooseModelTitle,
        Msg::Output,
        Msg::UnitsHelp,
        Msg::Units,
        Msg::UnitsDefault,
        Msg::HelpStep,
        Msg::UnitMicrometres,
        Msg::UnitMillimetres,
        Msg::UnitCentimetres,
        Msg::UnitMetres,
        Msg::UnitInches,
        Msg::UnitFeet,
        Msg::ChooseWhereToSave,
        Msg::NoticeFolder,
        Msg::NoticeUnsupported,
        Msg::NoticeNoOpenDialog,
        Msg::NoticeNoSaveDialog,
        Msg::ReadingModel,
        Msg::ErrCannotAccess,
        Msg::ErrInvalidFile,
        Msg::ErrSeveralObjects,
        Msg::ErrUnsupportedFeature,
        Msg::ErrUnsuitable,
        Msg::ErrOutputExists,
        Msg::ErrOutputIsInput,
        Msg::ErrWorkerStopped,
        Msg::QueueTitle,
        Msg::QueueWaiting,
        Msg::QueueConverting,
        Msg::QueueDone,
        Msg::QueueDoneVoids,
        Msg::QueueRefused,
        Msg::QueueNotConverted,
        Msg::QueueCancelled,
        Msg::QueueNotAModel,
        Msg::QueueConvertAll,
        Msg::QueueCancel,
        Msg::QueueCancelling,
        Msg::QueueClose,
        Msg::QueueProgress,
        Msg::QueueResults,
        Msg::QueueNextToModels,
        Msg::QueueInFolder,
        Msg::QueueChooseFolder,
        Msg::QueueReplace,
        Msg::QueueUnitsKeep,
        Msg::QueueSummary,
        Msg::QueueFolderDialogTitle,
        Msg::NoticeNoModels,
        Msg::NoticeNoFolderDialog,
        Msg::DropSeveralHint,
        Msg::BinaryStl,
        Msg::AsciiStl,
        Msg::RowTriangles,
        Msg::RowVertices,
        Msg::RowBoundingBox,
        Msg::RowSurfaceArea,
        Msg::RowVolume,
        Msg::RowShells,
        Msg::RowWatertight,
        Msg::RowOrientation,
        Msg::Yes,
        Msg::No,
        Msg::OrientationConsistent,
        Msg::OrientationInconsistent,
        Msg::NoUnitsNote,
        Msg::UnitDeclaredNote,
        Msg::WarningLine,
        Msg::NoteLine,
        Msg::ValidClosedSolid,
        Msg::IssueBoundaryEdges,
        Msg::IssueNonManifoldEdges,
        Msg::IssueInconsistentEdges,
        Msg::IssueInverted,
        Msg::IssueDegenerateTriangles,
        Msg::StepExport,
        Msg::ExportReady,
        Msg::ExportNotYet,
        Msg::BlockBoundaryEdges,
        Msg::BlockNonManifoldEdges,
        Msg::BlockInconsistentEdges,
        Msg::BlockDegenerateTriangles,
        Msg::BlockNoTriangles,
        Msg::BlockInwardShells,
        Msg::BlockFlatShells,
        Msg::BlockTopology,
        Msg::WarnTrailingBytes,
        Msg::WarnTurnedInsideOut,
        Msg::WarnDroppedTriangles,
        Msg::WarnWeldedVertices,
        Msg::WarnRemovedDegenerate,
        Msg::WarnRemovedDuplicates,
        Msg::WarnFlippedTriangles,
        Msg::WarnFilledHoles,
        Msg::WarnSkippedObjects,
        Msg::WarnCountFromSize,
        Msg::Convert,
        Msg::ConvertDisabled,
        Msg::Converting,
        Msg::SavedTo,
        Msg::SaveDialogTitle,
        Msg::StepFilesFilter,
        Msg::Fit,
        Msg::FitHint,
        Msg::UpZ,
        Msg::UpY,
        Msg::ControlsHint,
        Msg::PreviewUnavailable,
        Msg::ProblemNeedsOpenGl,
        Msg::ProblemTooLarge,
        Msg::ProblemNoContext,
        Msg::ProblemOpenGl,
        Msg::ViewModel,
        Msg::ViewDeviation,
        Msg::ViewShapes,
        Msg::Analysing,
        Msg::AnalysisFailed,
        Msg::ColoursUnavailable,
        Msg::LegendDeviation,
        Msg::DevHint,
        Msg::DevLargest,
        Msg::DevMean,
        Msg::DevP95,
        Msg::LegendShapes,
        Msg::KindPlane,
        Msg::KindCylinder,
        Msg::KindCone,
        Msg::KindTorus,
        Msg::KindSphere,
        Msg::KindFreeForm,
        Msg::KindLeftover,
        Msg::LeftoverHint,
        Msg::FacesTitle,
        Msg::SortedWorstFirst,
        Msg::SortedLargestFirst,
        Msg::AllRecognised,
        Msg::ListCapped,
        Msg::RowMaxDeviation,
        Msg::RowMeanDeviation,
        Msg::RowRadius,
        Msg::RowLength,
        Msg::RowAxis,
        Msg::RowHalfAngle,
        Msg::RowRingRadius,
        Msg::RowTubeRadius,
        Msg::RowNormal,
        Msg::RowConcave,
        Msg::MenuReportProblem,
        Msg::MenuSendFeedback,
        Msg::MenuAbout,
        Msg::AboutTitle,
        Msg::FbTitleProblem,
        Msg::FbTitleFeedback,
        Msg::FbClose,
        Msg::FbKindProblem,
        Msg::FbKindRequest,
        Msg::FbKindFeedback,
        Msg::FbLabelProblem,
        Msg::FbLabelRequest,
        Msg::FbLabelFeedback,
        Msg::FbAnyLanguage,
        Msg::FbBoxesHint,
        Msg::FbLooksPrivate,
        Msg::FbInputType,
        Msg::FbOutputType,
        Msg::FbTypeOther,
        Msg::FbTypeNone,
        Msg::FbSystem,
        Msg::FbSystemLooking,
        Msg::FbVersion,
        Msg::FbTechnical,
        Msg::FbTechnicalHint,
        Msg::FbAttach,
        Msg::FbAttachHow,
        Msg::FbModel,
        Msg::FbResult,
        Msg::FbNoModel,
        Msg::FbNoResult,
        Msg::FbChooseFile,
        Msg::FbTooBig,
        Msg::FbCopiedAsIs,
        Msg::FbPublic,
        Msg::FbPrivateEmail,
        Msg::FbNothingSent,
        Msg::FbPreview,
        Msg::FbBack,
        Msg::FbCopy,
        Msg::FbSave,
        Msg::FbOpen,
        Msg::FbNeedText,
        Msg::FbNeedTick,
        Msg::FbSaveDialogTitle,
        Msg::FbZipFilter,
        Msg::FbCopied,
        Msg::FbSaving,
        Msg::FbSaved,
        Msg::FbSaveFailed,
        Msg::FbSavedNoDialog,
        Msg::FbOverLimit,
        Msg::FbOpened,
        Msg::FbCutNote,
        Msg::FbAttachReminder,
        Msg::FbPreviewIntro,
        Msg::FbPreviewTitle,
        Msg::FbAddress,
        Msg::FbZipHolds,
        Msg::FbCutMarker,
        Msg::FbClear,
        Msg::FbTextCut,
        Msg::FbBoxesAny,
        Msg::MenuModelColour,
        Msg::ModelColourChoose,
        Msg::ModelColourReset,
    ];
}
