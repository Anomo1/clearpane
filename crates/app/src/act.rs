//! Everything a control, a key or a menu entry can ask for.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Nothing,
    Prev, Next,
    Rotate(bool),
    Delete, Undo,
    Info,
    ZoomIn, ZoomOut, Fit, Full100, ZoomToggle,
    Edit, Fullscreen, More,
    Minimize, Maximize, Close,
    Open, CopyImage, CopyPath, CopyPosition, CopyColor, ShowInFolder, OpenWith,
    DeleteForever, CloseDialog,
    Feel(u8), FeelKeep,
    // windows and lists
    NewWindow, Compare, KeepView, OnTop, Subfolders, OrderMenu, Order(u8), SetOne(bool), SetPlayer(bool), Paste,
    // the overview, and things done to one or many files; `true` asks for the folder
    Grid, Cell(usize), CellWindow(usize), Pick(usize), PickAll, GridSize(bool), MoveTo(bool), CopyTo(bool), CopyFiles, Rename, NameField, NameOk, Convert, ConvKind(u8), ConvSide(u8), ConvSub(bool), ConvStrip, ConvGo,
    ReadText, Map, SlideSecs(u8), SlideMixed, CheckUpdate, GetUpdate,
    // what is this? (sky pictures)
    WhatIs, SkyClose, SkyRetry, SkyLink(u8), /// show a nearby object on the picture, and back
    SkyGo(u8), SkyBack,
    // video and sound
    Play, PlayIs(bool), Skip(i32), Frame(bool), Seek, Volume, Mute, SpeedMenu, Speed(u8), TrackMenu, /// subtitle or not, number
    Track(bool, i64), StartOver,
    // the rest of the viewer
    Go(usize), Strip, Slideshow, SaveCopy, Print, Wallpaper,
    Settings, CloseSettings, SetTheme(u8), SetLang(u8), SetWheel(bool), SetZoom, SetCache, SetSave(u8), SetQuality, Flip(u8), ClearCache, CachePlace, MakeDefault, Licences,
    // the editor
    EdTool(u8), EdCancel, EdKeep, EdDiscard, EdSave, EdSaveMenu, EdStrip, EdReplace, EdStop, EdUndo, EdRedo, EdReset, EdCompare, EdRatio(u8), EdTurn(bool), EdFlip(bool), EdFill(u8), EdAuto(u8), EdMore, EdChannel(u8),
    EdAngle, EdSlide(u8), EdFrame, EdCurve, /// a typed number
    Field(u8),
    EdTilt(bool), EdLook(u8), EdStrength, EdKind(u8), EdInk(u8), EdThick, EdErase, EdMark, EdText, EdCure(u8), EdBrush, EdSource, EdFix, EdPercent(u8), EdUnder(u8),
    // films and sound
    CutStart, CutEnd, CutSplit, CutDrop, CutEdge(u16), CutSpeed, CutPitch, CutVolume, CutMute, CutFadeIn, CutFadeOut, CutLevel, CutOut(u8), CutFast(bool), CutSize(u8), StopSave(u64), ShowSaved, EditAgain,
}
