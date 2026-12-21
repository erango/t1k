//! App-level actions.

use gpui::{actions, Action, SharedString};

actions!(t1k, [Quit, NewTab, CloseTab, NextTab, PrevTab, SelectTab1, SelectTab2, SelectTab3,
    SelectTab4, SelectTab5, SelectTab6, SelectTab7, SelectTab8, SelectTab9,
    ToggleAppearance, FollowSystemAppearance, ToggleSidebar, ToggleActiveOnly, TogglePinTab, JumpToNeeds, ToggleSwitcher, ToggleOverview, RenameTab, ToggleOutputs, OpenSettings, JumpToNeedsBack,
    IncreaseFontSize, DecreaseFontSize, ResetFontSize, SplitRight, SplitDown, FocusPaneLeft, FocusPaneRight, FocusPaneUp, FocusPaneDown, FocusNextPane, ZoomPane, ToggleBroadcast, NewWindow, MoveTabToNewWindow, ToggleTriggersPaused, BroadcastGroup, BroadcastPick, GoBack, GoForward, ToggleCommandPalette, ShowAbout, CheckForUpdates, ShowUpdate, ReportBug, OpenRepo, ShowThemePicker, MoveGroupUp, MoveGroupDown, ReopenClosedTab, UndoMove,
        Undo, RunSetup, ToggleSecureInput, ViewerCopy, ViewerSelectAll, RestartApp]);

/// Pick a theme by name. It fills the dark or light slot, matching the theme's appearance.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = t1k, no_json)]
pub struct SelectTheme {
    pub name: SharedString,
}
