// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Builds the QML module `app.nectarlink` (QML files compiled ahead of time,
//! Rust QObjects, C++ helpers), compiles in the bundled fonts, gives the
//! executable its icon and version information, and links the Windows
//! libraries C++ uses.

use std::{
    fs,
    path::{Path, PathBuf},
};

use cxx_qt_build::{CxxQtBuilder, QmlFile, QmlModule};
#[cfg(windows)]
use windows::{
    Win32::Graphics::Direct3D::{Fxc::D3DCompile, ID3DBlob},
    core::s,
};

// The mark the app draws at runtime, rendered here for the .exe's icon.
#[path = "src/mark.rs"]
mod mark;

const QML: &[&str] = &[
    "qml/App.qml",
    "qml/CameraWindow.qml",
    "qml/EdgeDropWindow.qml",
    "qml/IslandWindow.qml",
    "qml/LaserDot.qml",
    "qml/LaserOverlay.qml",
    "qml/MainWindow.qml",
    "qml/MediaFlyoutWindow.qml",
    "qml/MirrorWindow.qml",
    "qml/PcScreenWindow.qml",
    "qml/ShelfWindow.qml",
    "qml/components/AdbConnectPanel.qml",
    "qml/components/AdbListSheet.qml",
    "qml/components/AgentConfirmSheet.qml",
    "qml/components/AgentLimits.qml",
    "qml/components/AgentRequestLine.qml",
    "qml/components/AgentWords.qml",
    "qml/components/AskSheet.qml",
    "qml/components/AgentsSection.qml",
    "qml/components/AppGroupSheet.qml",
    "qml/components/AppIcon.qml",
    "qml/components/AppsSheet.qml",
    "qml/components/AutomationRuleEditor.qml",
    "qml/components/AutomationRulePhone.qml",
    "qml/components/Avatar.qml",
    "qml/components/Badge.qml",
    "qml/components/BatteryPillText.qml",
    "qml/components/Button.qml",
    "qml/components/CallAudioTestCard.qml",
    "qml/components/CallCard.qml",
    "qml/components/VoiceChatCard.qml",
    "qml/components/ChargeTargetPicker.qml",
    "qml/components/ChatAttachment.qml",
    "qml/components/ChatNote.qml",
    "qml/components/ChatPasteSheet.qml",
    "qml/components/PictureViewer.qml",
    "qml/components/ZoomImage.qml",
    "qml/components/CaptionButtons.qml",
    "qml/components/CaptionHole.qml",
    "qml/components/Card.qml",
    "qml/components/ClipboardAccessCard.qml",
    "qml/components/Chip.qml",
    "qml/components/ClipboardExcludedAppsRow.qml",
    "qml/components/ClipboardExcludedAppsSheet.qml",
    "qml/components/ConfirmSheet.qml",
    "qml/components/ContextMenu.qml",
    "qml/components/CodeDigits.qml",
    "qml/components/CommandPalette.qml",
    "qml/components/ModalLayer.qml",
    "qml/components/DeckBadge.qml",
    "qml/components/Divider.qml",
    "qml/components/GlassRim.qml",
    "qml/components/GoBackSheet.qml",
    "qml/components/HdcControl.qml",
    "qml/components/PageColumn.qml",
    "qml/components/HeldValue.qml",
    "qml/components/HotkeyField.qml",
    "qml/components/ShortcutRow.qml",
    "qml/components/AdbShortcutRows.qml",
    "qml/components/PageHost.qml",
    "qml/components/QuietCollect.qml",
    "qml/components/DoctorSheet.qml",
    "qml/components/WebShareSheet.qml",
    "qml/components/DoorbellPairingSheet.qml",
    "qml/components/IphoneBluetoothSheet.qml",
    "qml/components/ShareToSheet.qml",
    "qml/components/WhatsNewPanel.qml",
    "qml/components/PairingNotice.qml",
    "qml/components/PendingQueuePanel.qml",
    "qml/components/HistoryItem.qml",
    "qml/components/HomeCardFrame.qml",
    "qml/components/HomeChooseSheet.qml",
    "qml/components/HomeDeviceLayout.qml",
    "qml/components/HomeEditBar.qml",
    "qml/components/HomeGallerySheet.qml",
    "qml/components/HomeGrid.qml",
    "qml/components/HomeLayoutController.qml",
    "qml/components/HomePlayerPanel.qml",
    "qml/components/Icon.qml",
    "qml/components/PathIcon.qml",
    "qml/components/PcScreenBar.qml",
    "qml/components/PcScreenCopyHint.qml",
    "qml/components/PcScreenMenu.qml",
    "qml/components/PcScreenStatus.qml",
    "qml/components/StrokeIcon.qml",
    "qml/components/SettingsIcon.qml",
    "qml/components/IconButton.qml",
    "qml/components/IslandMenu.qml",
    "qml/components/ToolbarIconButton.qml",
    "qml/components/KeyLockedPanel.qml",
    "qml/components/KeyringPanel.qml",
    "qml/components/CoreStoppedPanel.qml",
    "qml/components/KeymapEditor.qml",
    "qml/components/KeymapOverlay.qml",
    "qml/components/LanguageSheet.qml",
    "qml/components/LayerGate.qml",
    "qml/components/ListGlides.qml",
    "qml/components/ListRow.qml",
    "qml/components/LoopClock.qml",
    "qml/components/MediaTrayRows.qml",
    "qml/components/MediaHandoffToggles.qml",
    "qml/components/PhoneControlsSections.qml",
    "qml/components/LockChip.qml",
    "qml/components/NavItem.qml",
    "qml/components/NavRail.qml",
    "qml/components/NewPill.qml",
    "qml/components/NotificationAppRow.qml",
    "qml/components/NotificationAppSheet.qml",
    "qml/components/NotificationImageSheet.qml",
    "qml/components/NotificationItem.qml",
    "qml/components/NotificationUndoBar.qml",
    "qml/components/NowPlaying.qml",
    "qml/components/NowPlayingSelection.qml",
    "qml/components/OpenLinkSheet.qml",
    "qml/components/OwnPopupAppsSheet.qml",
    "qml/components/OwnPopupCard.qml",
    "qml/components/OwnPopupsWindow.qml",
    "qml/components/PhoneFilesPane.qml",
    "qml/components/PhoneFolderBrowser.qml",
    "qml/components/PhoneFront.qml",
    "qml/components/PhonePictureRow.qml",
    "qml/components/PhoneInstallPane.qml",
    "qml/components/PhonePickerSheet.qml",
    "qml/components/PickerOpener.qml",
    "qml/components/MirrorDragTray.qml",
    "qml/components/QrCode.qml",
    "qml/components/QuickActionStrip.qml",
    "qml/components/QuickActionTile.qml",
    "qml/components/QuickToggleButton.qml",
    "qml/components/QuitFlow.qml",
    "qml/components/QuitRow.qml",
    "qml/components/QuitSheet.qml",
    "qml/components/FirstCloseSheet.qml",
    "qml/components/CloseChoiceRow.qml",
    "qml/components/TrayClickRows.qml",
    "qml/components/TrayActionSheet.qml",
    "qml/components/CallMediaRows.qml",
    "qml/components/RelaySheet.qml",
    "qml/components/ReportSheet.qml",
    "qml/components/YourReportsSheet.qml",
    "qml/components/CrashCard.qml",
    "qml/components/DesktopShortcutRows.qml",
    "qml/components/DeviceMenu.qml",
    "qml/components/DeviceMenuRow.qml",
    "qml/components/DevicePillBar.qml",
    "qml/components/ShownDevice.qml",
    "qml/components/RailDevice.qml",
    "qml/components/RailDeviceStack.qml",
    "qml/components/RailNavList.qml",
    "qml/components/RailPagesSheet.qml",
    "qml/components/RailPlace.qml",
    "qml/components/RailTip.qml",
    "qml/components/RoundedImage.qml",
    "qml/components/SeenFrames.qml",
    "qml/components/Segmented.qml",
    "qml/components/ScrollRail.qml",
    "qml/components/Selection.qml",
    "qml/components/Sheet.qml",
    "qml/components/ShelfDevicePicker.qml",
    "qml/components/ShelfEdgeIndicator.qml",
    "qml/components/BesideZoneParts.qml",
    "qml/components/BesideZonePreview.qml",
    "qml/components/MonitorsSheet.qml",
    "qml/components/Spinner.qml",
    "qml/components/SyncModel.qml",
    "qml/components/StarPrompt.qml",
    "qml/components/DiscordPresenceRow.qml",
    "qml/components/DiscordPrompt.qml",
    "qml/components/StatusDot.qml",
    "qml/components/BatteryMark.qml",
    "qml/components/Toast.qml",
    "qml/components/Toggle.qml",
    "qml/components/MotionSpring.qml",
    "qml/components/ChangingText.qml",
    "qml/components/Glide.qml",
    "qml/components/GlideRun.qml",
    "qml/components/Glides.qml",
    "qml/components/Grow.qml",
    "qml/components/HeightEdge.qml",
    "qml/components/Lively.qml",
    "qml/components/Marker.qml",
    "qml/components/Opener.qml",
    "qml/components/Picture.qml",
    "qml/components/PopOut.qml",
    "qml/components/RowLeaves.qml",
    "qml/components/TransferItem.qml",
    "qml/components/ValueSlider.qml",
    "qml/components/WheelScroll.qml",
    "qml/components/WindowPlacement.qml",
    "qml/components/SwitchBar.qml",
    "qml/components/Txt.qml",
    "qml/components/FeatureDeviceCards.qml",
    "qml/components/EmptyState.qml",
    "qml/components/FirstPhoneSharing.qml",
    "qml/components/Field.qml",
    "qml/components/FittedImage.qml",
    "qml/components/FieldArea.qml",
    "qml/components/FilePicker.qml",
    "qml/components/FolderPicker.qml",
    "qml/components/FocusRing.qml",
    "qml/components/FoldHeader.qml",
    "qml/components/PermissionsSection.qml",
    "qml/components/RelatedLink.qml",
    "qml/components/SettingsFolds.qml",
    "qml/components/SettingsLogic.qml",
    "qml/components/SettingsNav.qml",
    "qml/components/SettingsSection.qml",
    "qml/components/SettingsBody.qml",
    "qml/components/OnDemand.qml",
    "qml/components/SecureDesktopControlRow.qml",
    "qml/components/StatusChip.qml",
    "qml/components/UnlockExtra.qml",
    "qml/components/DeckEditorSheet.qml",
    "qml/components/DeckHeaderCard.qml",
    "qml/components/DeckKeyField.qml",
    "qml/components/DeckPageNameSheet.qml",
    "qml/components/DeckPageTabs.qml",
    "qml/components/DeckResetSheet.qml",
    "qml/components/DeckTileGrid.qml",
    "qml/components/MainArtworkAmbient.qml",
    "qml/components/MainContinuityPasteSheet.qml",
    "qml/components/MainPcAudioPromptSheet.qml",
    "qml/components/MainPcMirrorPromptSheet.qml",
    "qml/components/WifiOfferSheet.qml",
    "qml/components/WifiShareSheet.qml",
    "qml/components/MainRemotePromptSheet.qml",
    "qml/components/MainRingingSheet.qml",
    "qml/components/MainTopBar.qml",
    "qml/components/MainTopBarActions.qml",
    "qml/components/UpdateButton.qml",
    "qml/components/NowPlayingChips.qml",
    "qml/components/NowPlayingExpandedControls.qml",
    "qml/components/NowPlayingHeader.qml",
    "qml/components/NowPlayingOtherPlayers.qml",
    "qml/components/NowPlayingProgress.qml",
    "qml/components/NowPlayingSourceDots.qml",
    "qml/components/NowPlayingTrack.qml",
    "qml/components/PhoneFilesHeads.qml",
    "qml/components/PhoneFilesJobBar.qml",
    "qml/components/PhoneFilesListArea.qml",
    "qml/components/PhoneFilesNameSheet.qml",
    "qml/components/PhoneFilesToolbar.qml",
    "qml/components/WalkthroughDoneStep.qml",
    "qml/components/WalkthroughInstallStep.qml",
    "qml/components/WalkthroughOptionalStep.qml",
    "qml/components/WalkthroughPairStep.qml",
    "qml/components/WalkthroughPrivacyStep.qml",
    "qml/components/WalkthroughShareStep.qml",
    "qml/components/WalkthroughStage.qml",
    "qml/components/WalkthroughWelcomeStep.qml",
    "qml/components/IslandCompactView.qml",
    "qml/components/IslandExpandedView.qml",
    "qml/components/IslandStatusDetails.qml",
    "qml/components/IslandStatusMark.qml",
    "qml/components/MessagesAttachMenu.qml",
    "qml/components/MessagesBubble.qml",
    "qml/components/MessagesKeptRow.qml",
    "qml/components/MessagesChatHeader.qml",
    "qml/components/MessagesComposer.qml",
    "qml/components/MessagesContactSuggestions.qml",
    "qml/components/MessagesDeleteSheet.qml",
    "qml/components/MessagesFound.qml",
    "qml/components/MessagesFoundRow.qml",
    "qml/components/MessagesImagePreviewSheet.qml",
    "qml/components/MessagesThreadRow.qml",
    "qml/components/MirrorHintBanner.qml",
    "qml/components/MirrorEnterQuestion.qml",
    "qml/components/MirrorKeymapWarning.qml",
    "qml/components/MirrorNavPill.qml",
    "qml/components/MirrorNoticePill.qml",
    "qml/components/MirrorStatusOverlay.qml",
    "qml/components/MirrorToolbarMenu.qml",
    "qml/components/PhotosAlbumRow.qml",
    "qml/components/PhotosDeleteSheet.qml",
    "qml/components/PhotosMoveSheet.qml",
    "qml/components/PhotosPhotoTile.qml",
    "qml/components/PhotosToolbarActions.qml",
    "qml/components/PhotosTransferCard.qml",
    "qml/components/PhotosVideo.qml",
    "qml/components/PhotosVideoControls.qml",
    "qml/components/PhotosVideoWindow.qml",
    "qml/components/ProgressBar.qml",
    "qml/components/PhotosViewerStage.qml",
    "qml/components/ShelfClearSheet.qml",
    "qml/components/ShelfClipRows.qml",
    "qml/components/Shield.qml",
    "qml/components/ShelfClipText.qml",
    "qml/components/ShelfDropBanner.qml",
    "qml/components/ShelfHost.qml",
    "qml/components/ShelfEditSheet.qml",
    "qml/components/ShelfPickerSearch.qml",
    "qml/components/SettingsDevicesSection.qml",
    "qml/components/SettingsPermissionsSection.qml",
    "qml/components/SettingsInstallPhoneSection.qml",
    "qml/components/SettingsCallsSection.qml",
    "qml/components/SettingsMessagesSection.qml",
    "qml/components/SettingsNotificationsSection.qml",
    "qml/components/SettingsPhotosSection.qml",
    "qml/components/SettingsFilesSection.qml",
    "qml/components/SettingsClipboardSection.qml",
    "qml/components/SettingsScreenSection.qml",
    "qml/components/SettingsCameraSection.qml",
    "qml/components/SettingsSoundSection.qml",
    "qml/components/SettingsSpeakerBoostRow.qml",
    "qml/components/SettingsControlSection.qml",
    "qml/components/SettingsLockWakeSection.qml",
    "qml/components/SettingsAppearanceSection.qml",
    "qml/components/SettingsGeneralSection.qml",
    "qml/components/SettingsShortcutsSection.qml",
    "qml/components/SettingsAgentsSection.qml",
    "qml/components/SettingsStorageSection.qml",
    "qml/components/SettingsConnectionSection.qml",
    "qml/components/SettingsUpdatesSection.qml",
    "qml/components/SettingsHelpSection.qml",
    "qml/components/HomeActionTile.qml",
    "qml/components/HomeToggleSlider.qml",
    "qml/components/HomeSoundLevels.qml",
    "qml/components/HomeTransferRows.qml",
    "qml/components/HomeLocalSendPeers.qml",
    "qml/components/HomeWhatsNewCard.qml",
    "qml/components/HomeHiveInviteCard.qml",
    "qml/components/HomeNoPhoneCard.qml",
    "qml/components/HomeStandaloneTransfersCard.qml",
    "qml/components/HomeCallCard.qml",
    "qml/components/HomeWebcamCard.qml",
    "qml/components/HomeTransfersCard.qml",
    "qml/components/HomeDeviceCard.qml",
    "qml/components/HomePhoneControlsCard.qml",
    "qml/components/HomeNowPlayingCard.qml",
    "qml/components/HomeQuickActionsCard.qml",
    "qml/components/HomeLocalSendCard.qml",
    "qml/components/HomeTypeOnPhoneCard.qml",
    "qml/components/HomeNotificationsCard.qml",
    "qml/components/HomeChatCard.qml",
    "qml/components/HomeTimelineCard.qml",
    "qml/components/HomeEmptyState.qml",
    "qml/components/HomeNicknameSheet.qml",
    "qml/components/HomeUnencryptedSheet.qml",
    "qml/components/HomeHistorySheet.qml",
    "qml/components/HomeClipboardSheet.qml",
    "qml/pages/AdbPage.qml",
    "qml/pages/AppsPage.qml",
    "qml/pages/CallsPage.qml",
    "qml/pages/ChatPage.qml",
    "qml/pages/DeckPage.qml",
    "qml/pages/FeaturesGuidePage.qml",
    "qml/pages/HomePage.qml",
    "qml/pages/MessagesPage.qml",
    "qml/pages/NotificationsPage.qml",
    "qml/pages/PairingPanel.qml",
    "qml/pages/PhotosPage.qml",
    "qml/pages/SettingsPage.qml",
    "qml/pages/TimelinePage.qml",
    "qml/pages/WalkthroughPage.qml",
    "qml/pages/WelcomePage.qml",
    "qml/components/HiveBackdrop.qml",
    "qml/setup/SadBee.qml",
    "qml/setup/SetupButton.qml",
    "qml/setup/SetupWindow.qml",
    "qml/setup/WhoChoices.qml",
];

/// QML singletons.
const QML_SINGLETONS: &[&str] = &[
    "qml/Tokens.qml",
    "qml/Theme.qml",
    "qml/Format.qml",
    "qml/Icons.qml",
    "qml/Iphone.qml",
    "qml/StrokeIcons.qml",
    "qml/Links.qml",
    "qml/NotificationList.qml",
    "qml/ModalStack.qml",
];

/// Bundled fonts (under `assets`), compiled in under `:/fonts/`: the text
/// faces, and the icon font `cargo xtask icons` cuts from Material Symbols.
const FONTS: &[&str] = &[
    "fonts/Figtree.ttf",
    "fonts/InstrumentSerif-Regular.ttf",
    "fonts/SpaceMono-Regular.ttf",
    "fonts/SpaceMono-Bold.ttf",
    "fonts/VazirmatnNL.ttf",
    ICON_FONT,
];
const ICON_FONT: &str = "icons/MaterialSymbolsRounded-NL.ttf";

/// Cargo watches some of the files this script writes, because resource lists
/// name them. A file newer than the script's run makes the next build start
/// over, C++ included, so what is written here gets an old date. What goes
/// into it is watched itself.
fn write_if_changed(path: &Path, content: impl AsRef<[u8]>) {
    let bytes = content.as_ref();
    if fs::read(path).ok().as_deref() != Some(bytes) {
        fs::write(path, bytes).unwrap_or_else(|e| panic!("write {}: {e}", path.display()));
    }
    date_back(path);
}

/// Dates a generated file 2000-01-01, see [`write_if_changed`]. Without it
/// the build still works, only slower.
fn date_back(path: &Path) {
    let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(946_684_800);
    let _ = fs::File::options().write(true).open(path).and_then(|f| f.set_modified(old));
}

/// Writes a resource file listing the fonts (they live outside this crate,
/// so each needs an alias) and returns its path.
fn fonts_qrc() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let mut qrc = String::from("<RCC>\n  <qresource prefix=\"/fonts\">\n");
    for font in FONTS {
        let path = dir.join(font).canonicalize().unwrap_or_else(|e| {
            if *font == ICON_FONT {
                panic!("missing the icon font assets/{font} ({e}): run `cargo xtask icons`")
            }
            panic!("missing font {font}: {e}")
        });
        println!("cargo::rerun-if-changed={}", path.display());
        // rcc takes forward slashes; strip the verbatim prefix canonicalize adds.
        let path = path.display().to_string().trim_start_matches(r"\\?\").replace('\\', "/");
        let alias = font.rsplit('/').next().unwrap_or(font);
        qrc.push_str(&format!("    <file alias=\"{alias}\">{path}</file>\n"));
    }
    qrc.push_str("  </qresource>\n</RCC>\n");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR")).join("fonts.qrc");
    write_if_changed(&out, qrc);
    out
}

/// Windows only: the Qt Quick Controls style, as `:/qtquickcontrols2.conf`.
/// The app draws no Controls itself; only QtQuick.Dialogs' own dialog does,
/// when Windows' file picker can't be used. Qt would pick FluentWinUI3 on
/// Windows 11 and Windows on 10, which the package leaves out
/// (scripts/package.ps1), so the dialog uses Basic, which it keeps.
fn controls_conf_qrc() -> PathBuf {
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    let conf = out.join("qtquickcontrols2.conf");
    write_if_changed(&conf, "[Controls]\nStyle=Basic\n");
    let path = conf.display().to_string().replace('\\', "/");
    let qrc = format!(
        "<RCC>\n  <qresource prefix=\"/\">\n    \
         <file alias=\"qtquickcontrols2.conf\">{path}</file>\n  </qresource>\n</RCC>\n"
    );
    let qrc_path = out.join("controls.qrc");
    write_if_changed(&qrc_path, qrc);
    qrc_path
}

/// Icon sizes in the .exe: every size Explorer, the taskbar, Start and
/// Alt+Tab ask for at 100 to 200% scale. Windows takes an exact match, or
/// scales down the next size up, so each missing one comes out soft.
const ICON_SIZES: &[u32] = &[16, 20, 24, 30, 32, 36, 40, 48, 60, 64, 72, 80, 96, 128, 256];

/// An .ico file with the mark at every size: 32-bit bitmaps (alpha used,
/// AND mask empty), and the 256 px frame as a PNG, which Windows reads since
/// Vista and which keeps the file small.
fn icon_file() -> Vec<u8> {
    let images: Vec<Vec<u8>> = ICON_SIZES
        .iter()
        .map(|&size| {
            if size >= 256 {
                return mark::render_png(size as usize);
            }
            let rgba = mark::render(size as usize);
            let mask_row = size.div_ceil(32) * 4;
            let mut image = Vec::new();
            // BITMAPINFOHEADER; the height counts the color and mask halves.
            for field in [40, size, size * 2] {
                image.extend_from_slice(&field.to_le_bytes());
            }
            image.extend_from_slice(&1u16.to_le_bytes());
            image.extend_from_slice(&32u16.to_le_bytes());
            image.extend_from_slice(&[0; 24]);
            // Bottom-up BGRA rows.
            for row in rgba.chunks_exact(size as usize * 4).rev() {
                for p in row.as_chunks::<4>().0 {
                    image.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
                }
            }
            image.resize(image.len() + (mask_row * size) as usize, 0);
            image
        })
        .collect();
    let count = u16::try_from(images.len()).expect("a few sizes");
    let mut ico = Vec::new();
    for field in [0u16, 1, count] {
        ico.extend_from_slice(&field.to_le_bytes());
    }
    let mut offset = 6 + 16 * images.len();
    for (&size, image) in ICON_SIZES.iter().zip(&images) {
        // 256 is written as 0.
        let side = u8::try_from(size).unwrap_or(0);
        ico.extend_from_slice(&[side, side, 0, 0]);
        ico.extend_from_slice(&1u16.to_le_bytes());
        ico.extend_from_slice(&32u16.to_le_bytes());
        ico.extend_from_slice(&u32::try_from(image.len()).expect("small").to_le_bytes());
        ico.extend_from_slice(&u32::try_from(offset).expect("small").to_le_bytes());
        offset += image.len();
    }
    for image in images {
        ico.extend_from_slice(&image);
    }
    ico
}

/// Fragment shaders, served under `qrc:/shaders/`.
const SHADERS: &[&str] = &["darken.frag", "glassrim.frag", "hive.frag"];

/// Compiles the shaders with Qt's `qsb` when it can be found (next to qmake, or on PATH),
/// otherwise uses the compiled copies committed beside the sources. Returns the qrc path.
fn shaders_qrc() -> PathBuf {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("shaders");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    let qsb = std::env::var_os("QMAKE")
        .map(PathBuf::from)
        .and_then(|qmake| qmake.parent().map(|bin| bin.join("qsb")))
        .unwrap_or_else(|| PathBuf::from("qsb"));
    let mut qrc = String::from("<RCC>\n  <qresource prefix=\"/shaders\">\n");
    for shader in SHADERS {
        let source = src.join(shader);
        let committed = src.join(format!("{shader}.qsb"));
        println!("cargo::rerun-if-changed={}", source.display());
        println!("cargo::rerun-if-changed={}", committed.display());
        let built = out.join(format!("{shader}.qsb"));
        let compiled = std::process::Command::new(&qsb)
            .args(["--glsl", "100es,120,150", "--hlsl", "50", "--msl", "12", "-o"])
            .arg(&built)
            .arg(&source)
            .status()
            .is_ok_and(|s| s.success());
        if compiled {
            date_back(&built);
        }
        let path = if compiled { built } else { committed };
        let path = path.display().to_string().replace('\\', "/");
        qrc.push_str(&format!("    <file alias=\"{shader}.qsb\">{path}</file>\n"));
    }
    qrc.push_str("  </qresource>\n</RCC>\n");
    let qrc_path = out.join("shaders.qrc");
    write_if_changed(&qrc_path, qrc);
    qrc_path
}

/// The .exe's icon and version information (what Explorer, shortcuts and
/// Task Manager show).
fn windows_resources() {
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    let ico = out.join("nectarlink.ico");
    write_if_changed(&ico, icon_file());
    let version = std::env::var("CARGO_PKG_VERSION").expect("version");
    let numbers: Vec<&str> = version.split(['.', '-', '+']).take(3).collect();
    let numeric = format!("{},0", numbers.join(","));
    // No #include: numeric constants keep rc.exe off the SDK headers.
    // IDI_ICON1 is the name Qt looks for to give its windows their class icon. With
    // any other, they get the generic one, and the taskbar can show that at launch.
    // 0x40004 is VOS_NT_WINDOWS32, 0x1 is VFT_APP.
    let rc = format!(
        r#"IDI_ICON1 ICON "{ico}"
1 VERSIONINFO
FILEVERSION {numeric}
PRODUCTVERSION {numeric}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "The NectarLink Authors"
      VALUE "FileDescription", "NectarLink"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "nectarlink-desktop"
      VALUE "LegalCopyright", "GPL-3.0-or-later"
      VALUE "OriginalFilename", "nectarlink-desktop.exe"
      VALUE "ProductName", "NectarLink"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#,
        ico = ico.display().to_string().replace('\\', "/"),
    );
    let rc_path = out.join("nectarlink.rc");
    write_if_changed(&rc_path, rc);
    embed_resource::compile(&rc_path, embed_resource::NONE).manifest_required().expect("compile resources");
}

fn find_lrelease() -> Option<PathBuf> {
    if let Ok(custom) = std::env::var("LRELEASE") {
        let p = PathBuf::from(custom);
        if p.is_file() {
            return Some(p);
        }
    }
    // Next to qmake, or in the Qt that aqt set up (CI too).
    let qt_bins = [
        std::env::var_os("QMAKE").map(PathBuf::from).and_then(|q| q.parent().map(Path::to_path_buf)),
        std::env::var_os("QT_ROOT_DIR").map(|root| PathBuf::from(root).join("bin")),
    ];
    for bin_dir in qt_bins.into_iter().flatten() {
        for name in ["lrelease", "lrelease.exe", "lrelease-qt6"] {
            let candidate = bin_dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    for candidate in [
        "/usr/lib/qt6/bin/lrelease",
        "/usr/lib64/qt6/bin/lrelease",
        "/usr/bin/lrelease-qt6",
        "/usr/bin/lrelease",
    ] {
        let p = PathBuf::from(candidate);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn offered_languages(manifest_dir: &Path) -> std::collections::HashSet<String> {
    let mut set = std::collections::HashSet::new();
    let i18n_rs = manifest_dir.join("src").join("i18n.rs");
    println!("cargo:rerun-if-changed={}", i18n_rs.display());
    let Ok(src) = fs::read_to_string(&i18n_rs) else {
        return set;
    };
    let Some((_, rest)) = src.split_once("pub const LANGUAGES") else {
        return set;
    };
    let Some((table, _)) = rest.split_once("];") else {
        return set;
    };
    for part in table.split('(').skip(1) {
        if let Some(after_quote) = part.strip_prefix('"')
            && let Some((code, _)) = after_quote.split_once('"')
            && !code.is_empty()
        {
            set.insert(code.to_string());
        }
    }
    set
}

fn compile_translations() {
    let Ok(manifest_dir) = std::env::var("CARGO_MANIFEST_DIR") else {
        return;
    };
    let manifest_path = Path::new(&manifest_dir);
    let offered = offered_languages(manifest_path);
    let i18n_dir = manifest_path.join("i18n");
    println!("cargo:rerun-if-changed={}", i18n_dir.display());
    let Ok(entries) = fs::read_dir(&i18n_dir) else {
        return;
    };
    let ts_files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("ts"))
        .collect();
    for ts in &ts_files {
        println!("cargo:rerun-if-changed={}", ts.display());
    }
    if ts_files.is_empty() {
        return;
    }
    let Some(lrelease) = find_lrelease() else {
        println!(
            "cargo:warning=lrelease not found; skipping .qm compilation (install qt6-l10n-tools or set LRELEASE)"
        );
        return;
    };
    let Ok(out_dir) = std::env::var("OUT_DIR") else {
        return;
    };
    let out_path = PathBuf::from(out_dir);
    let profile_dir = out_path.ancestors().nth(3).map(Path::to_path_buf);

    for ts in ts_files {
        let Some(stem) = ts.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let Some(lang) = stem.strip_prefix("nectarlink_") else {
            continue;
        };
        if !offered.contains(lang) {
            continue;
        }
        let qm_name = format!("{stem}.qm");
        let out_qm = out_path.join(&qm_name);
        let compiled = std::process::Command::new(&lrelease)
            .arg("-silent")
            .arg(&ts)
            .arg("-qm")
            .arg(&out_qm)
            .status()
            .is_ok_and(|s| s.success());
        if !compiled {
            println!("cargo:warning={} couldn't compile {}", lrelease.display(), ts.display());
        }
        if compiled && let Some(ref target_dir) = profile_dir {
            let _ = fs::copy(&out_qm, target_dir.join(&qm_name));
        }
    }
}

#[cfg(target_os = "linux")]
fn qmake_query(prop: &str) -> Option<PathBuf> {
    let qmake = std::env::var("QMAKE").unwrap_or_else(|_| "qmake6".into());
    let out = std::process::Command::new(&qmake)
        .args(["-query", prop])
        .output()
        .or_else(|_| std::process::Command::new("qmake").args(["-query", prop]).output())
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!s.is_empty()).then(|| PathBuf::from(s))
}

#[cfg(target_os = "linux")]
fn prepare_shelf_focus_grab(out_dir: &Path) -> Option<(PathBuf, pkg_config::Library)> {
    let private_gui =
        qmake_query("QT_INSTALL_HEADERS")?.join("QtGui").join(qmake_query("QT_VERSION")?).join("QtGui");
    if !private_gui.join("qpa/qplatformnativeinterface.h").is_file() {
        return None;
    }

    let wayland = pkg_config::Config::new().cargo_metadata(false).probe("wayland-client").ok()?;
    let protocol = "cpp/protocols/hyprland-focus-grab-v1.xml";
    println!("cargo:rerun-if-changed={protocol}");
    for (mode, file) in [
        ("client-header", "hyprland-focus-grab-v1-client-protocol.h"),
        ("private-code", "hyprland-focus-grab-v1-protocol.c"),
    ] {
        let status = std::process::Command::new("wayland-scanner")
            .args([mode, protocol])
            .arg(out_dir.join(file))
            .status()
            .ok()?;
        if !status.success() {
            return None;
        }
    }
    Some((private_gui, wayland))
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn capture_shaders() {
    println!("cargo:rerun-if-changed=src/win/hdr.hlsl");
    println!("cargo:rerun-if-changed=src/win/video.hlsl");
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let hdr = (s!("hdr.hlsl"), include_bytes!("src/win/hdr.hlsl").as_slice());
    let video = (s!("video.hlsl"), include_bytes!("src/win/video.hlsl").as_slice());
    for ((name, source), entry, profile, file) in [
        (hdr, s!("vertex"), s!("vs_4_0"), "hdr.vs"),
        (hdr, s!("pixel"), s!("ps_4_0"), "hdr.ps"),
        (video, s!("vertex"), s!("vs_4_0"), "video.vs"),
        (video, s!("pixel"), s!("ps_4_0"), "video.ps"),
    ] {
        let mut code = None;
        let mut said = None;
        // SAFETY: the compiler reads the static source and writes owned blobs.
        unsafe {
            let done = D3DCompile(
                source.as_ptr().cast(),
                source.len(),
                name,
                None,
                None,
                entry,
                profile,
                0,
                0,
                &mut code,
                Some(&mut said),
            );
            let text = |blob: &ID3DBlob| {
                let bytes =
                    std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
                bytes.to_vec()
            };
            if let Err(e) = done {
                let said = said.as_ref().map(text).unwrap_or_default();
                panic!("compile {file}: {e}: {}", String::from_utf8_lossy(&said));
            }
            let code = code.expect("compiled shader");
            fs::write(out.join(file), text(&code)).expect("write shader");
        }
    }
}

fn main() {
    println!("cargo::rustc-check-cfg=cfg(linux_ffmpeg_video)");
    println!("cargo::rustc-check-cfg=cfg(linux_gst_nvenc)");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        build_linux_video_codec();
        println!("cargo:rerun-if-changed=cpp/linux_gst_nvenc.cpp");
        if let Ok(gst) = pkg_config::Config::new().cargo_metadata(false).probe("gstreamer-app-1.0")
            && let Ok(video) = pkg_config::Config::new().cargo_metadata(false).probe("gstreamer-video-1.0")
        {
            cc::Build::new()
                .cpp(true)
                .std("c++17")
                .includes(gst.include_paths.into_iter().chain(video.include_paths))
                .file("cpp/linux_gst_nvenc.cpp")
                .compile("nectarlink_gst_nvenc");
            println!("cargo::rustc-link-lib=dl");
            println!("cargo::rustc-cfg=linux_gst_nvenc");
        }
    }
    println!("cargo:rerun-if-changed=src/mark.rs");
    for qml in QML.iter().chain(QML_SINGLETONS.iter()) {
        println!("cargo:rerun-if-changed={qml}");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        windows_resources();
        #[cfg(windows)]
        capture_shaders();
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        compile_translations();
    }
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let focus_grab: Option<(PathBuf, pkg_config::Library)> = {
        #[cfg(target_os = "linux")]
        {
            prepare_shelf_focus_grab(&out_dir)
        }
        #[cfg(not(target_os = "linux"))]
        {
            None
        }
    };
    let layer_shell_hdr = out_dir.join("nl_layer_shell_config.h");
    let layer_shell_cfg = format!(
        "#pragma once\n#define NECTARLINK_HAS_SHELF_FOCUS_GRAB {}\n",
        u8::from(focus_grab.is_some()),
    );
    if fs::read_to_string(&layer_shell_hdr).ok().as_deref() != Some(&layer_shell_cfg) {
        fs::write(&layer_shell_hdr, layer_shell_cfg).expect("write nl_layer_shell_config.h");
    }
    // Loading the app's QML from a folder (`--qml-from`, debug builds only):
    // compiled into the C++ only when the target has debug assertions, the
    // same switch as the Rust side's `#[cfg(debug_assertions)]`. It is read
    // from Cargo's target cfg, never this script's own `cfg!(debug_assertions)`,
    // and not from `NDEBUG`, which cc never defines.
    let dev_qml = std::env::var_os("CARGO_CFG_DEBUG_ASSERTIONS").is_some();
    write_if_changed(
        &out_dir.join("nl_dev_qml_config.h"),
        format!("#pragma once\n#define NECTARLINK_DEV_QML {}\n", u8::from(dev_qml)),
    );

    // Nothing links in a lint, so it doesn't need the C++, which is most of
    // this script's time. cargo-clippy sets CLIPPY_ARGS; for a `cargo check`,
    // set NECTARLINK_LINT_ONLY. Watched, so a real build that finds a lint's
    // output runs the script again.
    println!("cargo::rerun-if-env-changed=CLIPPY_ARGS");
    println!("cargo::rerun-if-env-changed=NECTARLINK_LINT_ONLY");
    if std::env::var_os("CLIPPY_ARGS").is_some() || std::env::var_os("NECTARLINK_LINT_ONLY").is_some() {
        return;
    }

    let module = QmlModule::new("app.nectarlink")
        .qml_files(QML.iter().map(|f| QmlFile::from(*f)))
        .qml_files(QML_SINGLETONS.iter().map(|f| QmlFile::from(*f).singleton(true)));
    // Without a header root, cxx-qt-build doesn't watch this whole folder, which
    // made every Rust edit run this script again. Our headers are all in `cpp`.
    let mut builder = CxxQtBuilder::new_qml_module(module).crate_include_root(None).qt_module("Quick");
    println!("cargo::rerun-if-changed=cpp");
    if matches!(std::env::var("CARGO_CFG_TARGET_OS").as_deref(), Ok("linux" | "macos")) {
        builder = builder.qt_module("Widgets");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        builder = builder.qrc(controls_conf_qrc());
    }
    builder = builder.include_dir("cpp").include_dir(&out_dir);
    if let Some((ref private_gui, ref wayland)) = focus_grab {
        builder = builder
            .include_dir(private_gui)
            .cpp_files(["cpp/shelf_focus_grab.h", "cpp/shelf_focus_grab.cpp"]);
        for include in &wayland.include_paths {
            if include != Path::new("/usr/include") {
                builder = builder.include_dir(include);
            }
        }
    }
    builder = builder
        .cpp_files([
            "cpp/app_helpers.cpp",
            "cpp/app_helpers_internal.h",
            "cpp/frame_log.cpp",
            "cpp/animation_pacer.cpp",
            "cpp/stillness.cpp",
            "cpp/title_bar.cpp",
            "cpp/window_motion.cpp",
            "cpp/drag_guard.cpp",
            "cpp/i18n_helpers.cpp",
            "cpp/mac_helpers.cpp",
            "cpp/unix_event_loop.cpp",
            "cpp/linux_layer_shell.cpp",
            "cpp/linux_media_tray.cpp",
            "cpp/quit_watch.cpp",
            "cpp/closing_click.cpp",
            "cpp/drawing.cpp",
            "cpp/trial.cpp",
            "cpp/input_region.h",
            "cpp/input_region.cpp",
            "cpp/native_window.h",
            "cpp/native_window.cpp",
            "cpp/video_view.h",
            "cpp/video_view.cpp",
            "cpp/window_tiling.h",
            "cpp/window_tiling.cpp",
        ])
        .qrc(fonts_qrc())
        .qrc(shaders_qrc())
        .files([
            "src/bridge/native.rs",
            "src/bridge/app.rs",
            "src/bridge/clipboard_overlays.rs",
            "src/bridge/home_discovery.rs",
            "src/bridge/prompts.rs",
            "src/bridge/diagnostics.rs",
            "src/bridge/appearance.rs",
            "src/bridge/updater.rs",
            "src/bridge/adb_commands.rs",
            "src/bridge/agents.rs",
            "src/bridge/calls.rs",
            "src/bridge/chat.rs",
            "src/bridge/clipboard_history.rs",
            "src/bridge/contacts_backup.rs",
            "src/bridge/devices.rs",
            "src/bridge/folder_sync.rs",
            "src/bridge/history.rs",
            "src/bridge/iphone_bluetooth.rs",
            "src/bridge/keymap.rs",
            "src/bridge/media.rs",
            "src/bridge/messages.rs",
            "src/bridge/mirror.rs",
            "src/bridge/mirror_drag.rs",
            "src/bridge/notifications.rs",
            "src/bridge/own_popups.rs",
            "src/bridge/palette_results.rs",
            "src/bridge/pairing.rs",
            "src/bridge/phone_files.rs",
            "src/bridge/phone_install.rs",
            "src/bridge/phone_mic.rs",
            "src/bridge/phone_picker.rs",
            "src/bridge/phone_picture.rs",
            "src/bridge/photo_backup.rs",
            "src/bridge/photos.rs",
            "src/bridge/prefs.rs",
            "src/bridge/report.rs",
            "src/bridge/setup.rs",
            "src/bridge/share_to.rs",
            "src/bridge/shelf_items.rs",
            "src/bridge/texts_backup.rs",
            "src/bridge/timeline.rs",
            "src/bridge/transfers.rs",
            "src/bridge/web_share.rs",
            "src/bridge/video_player.rs",
            "src/bridge/webcam.rs",
            "src/bridge/wifi_share.rs",
        ]);
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        // SAFETY: only sets standard GCC/Clang visibility and section flags on our own C++ units.
        #[allow(unsafe_code)]
        unsafe {
            builder = builder.cc_builder(|cc| {
                cc.flag_if_supported("-fvisibility=hidden")
                    .flag_if_supported("-fvisibility-inlines-hidden")
                    .flag_if_supported("-fno-gnu-unique")
                    .flag_if_supported("-ffunction-sections")
                    .flag_if_supported("-fdata-sections");
            });
        }
    }
    builder.build();

    if let Some((_, wayland)) = focus_grab {
        cc::Build::new()
            .includes(&wayland.include_paths)
            // libwayland isn't linked (cpp/wayland_client_dyn.h).
            .define("wl_surface_interface", "nl_wl_surface_interface")
            .file(out_dir.join("hyprland-focus-grab-v1-protocol.c"))
            .compile("nectarlink_shelf_focus_protocol");
    }

    // The C++ window code calls DWM, GDI regions, Shell property store, and
    // user32 directly on Windows.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rustc-link-lib=dwmapi");
        println!("cargo:rustc-link-lib=gdi32");
        println!("cargo:rustc-link-lib=ole32");
        println!("cargo:rustc-link-lib=shell32");
        println!("cargo:rustc-link-lib=user32");
        // Trimmed Windows builds can lack the Cloud Files API, and Windows N
        // editions lack Media Foundation until the Media Feature Pack is added
        // (#883). Load them on first use so the app (and the installer, which
        // runs it) still starts there: storage.rs checks for the Cloud Files
        // API first, and every Media Foundation use goes through
        // `win::h264::ensure_mf_started`, which checks for it.
        if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
            for dll in ["cldapi.dll", "mfplat.dll", "mfreadwrite.dll", "mf.dll"] {
                println!("cargo:rustc-link-arg=/DELAYLOAD:{dll}");
            }
            println!("cargo:rustc-link-lib=delayimp");
        }
    } else if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-link-lib=Qt6Quick");
        println!("cargo:rustc-link-lib=Qt6Widgets");
        println!("cargo:rustc-link-arg=-Wl,--gc-sections");
        println!(
            "cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN:$ORIGIN/lib:$ORIGIN/../lib:$ORIGIN/../lib/nectarlink/lib"
        );
    } else if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        build_macos_audio_loopback();
        build_macos_clipboard();
        build_macos_contacts();
        build_macos_share();
        build_macos_trash();
        build_macos_window();
        build_macos_system();
        build_macos_status_item();
        build_macos_notify();
        build_macos_beacon();
        build_macos_doorbell();
        build_macos_sysext();
        build_macos_vcam();
        build_macos_video_player();
        println!("cargo:rustc-link-lib=framework=Accelerate");
        println!("cargo:rustc-link-lib=framework=AppKit");
        println!("cargo:rustc-link-lib=framework=Carbon");
        println!("cargo:rustc-link-lib=framework=Network");
        println!("cargo:rustc-link-lib=framework=Security");
        println!("cargo:rustc-link-lib=framework=SystemExtensions");
        println!("cargo:rustc-link-lib=framework=CoreGraphics");
        println!("cargo:rustc-link-lib=framework=CoreAudio");
        println!("cargo:rustc-link-lib=framework=AudioToolbox");
        println!("cargo:rustc-link-lib=framework=ImageIO");
        println!("cargo:rustc-link-lib=framework=IOKit");
        println!("cargo:rustc-link-lib=framework=ScreenCaptureKit");
        println!("cargo:rustc-link-lib=framework=CoreMedia");
        println!("cargo:rustc-link-lib=framework=CoreMediaIO");
        println!("cargo:rustc-link-lib=framework=CoreVideo");
        println!("cargo:rustc-link-lib=framework=Foundation");
        println!("cargo:rustc-link-lib=framework=AVFoundation");
        println!("cargo:rustc-link-lib=framework=QuartzCore");
        println!("cargo:rustc-link-lib=framework=Contacts");
        println!("cargo:rustc-link-lib=framework=CoreBluetooth");
        println!("cargo:rustc-link-lib=framework=UserNotifications");
    }
    println!("cargo:rerun-if-changed=cpp/app_helpers.h");
    println!("cargo:rerun-if-changed=cpp/app_helpers.cpp");
    println!("cargo:rerun-if-changed=cpp/app_helpers_internal.h");
    println!("cargo:rerun-if-changed=cpp/frame_log.cpp");
    println!("cargo:rerun-if-changed=cpp/animation_pacer.cpp");
    println!("cargo:rerun-if-changed=cpp/stillness.cpp");
    println!("cargo:rerun-if-changed=cpp/title_bar.cpp");
    println!("cargo:rerun-if-changed=cpp/window_motion.cpp");
    println!("cargo:rerun-if-changed=cpp/drag_guard.cpp");
    println!("cargo:rerun-if-changed=cpp/i18n_helpers.cpp");
    println!("cargo:rerun-if-changed=cpp/mac_helpers.cpp");
    println!("cargo:rerun-if-changed=cpp/unix_event_loop.cpp");
    println!("cargo:rerun-if-changed=cpp/linux_layer_shell.cpp");
    println!("cargo:rerun-if-changed=cpp/linux_media_tray.cpp");
    println!("cargo:rerun-if-changed=cpp/quit_watch.cpp");
    println!("cargo:rerun-if-changed=cpp/closing_click.cpp");
    println!("cargo:rerun-if-changed=cpp/drawing.cpp");
    println!("cargo:rerun-if-changed=cpp/trial.cpp");
    println!("cargo:rerun-if-changed=cpp/frame_stats.h");
    println!("cargo:rerun-if-changed=cpp/input_region.h");
    println!("cargo:rerun-if-changed=cpp/input_region.cpp");
    println!("cargo:rerun-if-changed=cpp/pill_region.h");
    println!("cargo:rerun-if-changed=cpp/native_window.h");
    println!("cargo:rerun-if-changed=cpp/native_window.cpp");
    println!("cargo:rerun-if-changed=cpp/video_view.h");
    println!("cargo:rerun-if-changed=cpp/video_view.cpp");
    println!("cargo:rerun-if-changed=cpp/window_tiling.h");
    println!("cargo:rerun-if-changed=cpp/window_tiling.cpp");
}

fn build_linux_video_codec() {
    println!("cargo::rerun-if-changed=cpp/linux_video_codec.h");
    println!("cargo::rerun-if-changed=cpp/linux_video_codec.cpp");
    println!("cargo::rerun-if-changed=cpp/linux_video_builtin.h");
    println!("cargo::rerun-if-changed=cpp/linux_video_dispatch.cpp");
    let libraries =
        ["libavcodec", "libavutil"].map(|name| pkg_config::Config::new().cargo_metadata(false).probe(name));
    let [Ok(codec), Ok(util)] = libraries else { return };
    let mut build = cc::Build::new();
    build.cpp(true).std("c++17").define("NECTARLINK_BUILTIN_VIDEO", None).file("cpp/linux_video_codec.cpp");
    for path in codec.include_paths.iter().chain(&util.include_paths) {
        build.include(path);
    }
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .file("cpp/linux_video_dispatch.cpp")
        .compile("nectarlink_linux_video_dispatch");
    build.compile("nectarlink_linux_video_codec");
    println!("cargo::rustc-link-lib=dl");
    println!("cargo::rustc-cfg=linux_ffmpeg_video");
}

fn build_macos_clipboard() {
    println!("cargo::rerun-if-changed=cpp/mac_clipboard.mm");
    cc::Build::new()
        .file("cpp/mac_clipboard.mm")
        .flag("-fobjc-arc")
        .flag("-std=c++17")
        .compile("nectarlink_mac_clipboard");
}

fn build_macos_share() {
    println!("cargo::rerun-if-changed=cpp/mac_share.mm");
    cc::Build::new()
        .file("cpp/mac_share.mm")
        .flag("-fobjc-arc")
        .flag("-std=c++17")
        .compile("nectarlink_mac_share");
}

fn build_macos_system() {
    println!("cargo::rerun-if-changed=cpp/mac_system.mm");
    cc::Build::new()
        .file("cpp/mac_system.mm")
        .flag("-fobjc-arc")
        .flag("-std=c++17")
        .compile("nectarlink_mac_system");
}

fn build_macos_trash() {
    println!("cargo::rerun-if-changed=cpp/mac_trash.mm");
    cc::Build::new()
        .file("cpp/mac_trash.mm")
        .flag("-fobjc-arc")
        .flag("-std=c++17")
        .compile("nectarlink_mac_trash");
}

fn build_macos_window() {
    println!("cargo::rerun-if-changed=cpp/mac_window.mm");
    cc::Build::new()
        .file("cpp/mac_window.mm")
        .flag("-fobjc-arc")
        .flag("-std=c++17")
        .compile("nectarlink_mac_window");
}

fn build_macos_status_item() {
    println!("cargo::rerun-if-changed=cpp/mac_status_item.mm");
    cc::Build::new()
        .file("cpp/mac_status_item.mm")
        .flag("-fobjc-arc")
        .flag("-std=c++17")
        .compile("nectarlink_mac_status_item");
}

fn build_macos_notify() {
    println!("cargo::rerun-if-changed=cpp/mac_notify.mm");
    cc::Build::new()
        .file("cpp/mac_notify.mm")
        .flag("-fobjc-arc")
        .flag("-std=c++17")
        .compile("nectarlink_mac_notify");
}

fn build_macos_beacon() {
    println!("cargo::rerun-if-changed=cpp/mac_beacon.mm");
    cc::Build::new()
        .file("cpp/mac_beacon.mm")
        .flag("-fobjc-arc")
        .flag("-std=c++17")
        .compile("nectarlink_mac_beacon");
}

fn build_macos_doorbell() {
    println!("cargo::rerun-if-changed=cpp/mac_doorbell.mm");
    cc::Build::new()
        .file("cpp/mac_doorbell.mm")
        .flag("-fobjc-arc")
        .flag("-std=c++17")
        .compile("nectarlink_mac_doorbell");
}

fn build_macos_sysext() {
    println!("cargo::rerun-if-changed=cpp/mac_sysext.mm");
    cc::Build::new()
        .file("cpp/mac_sysext.mm")
        .flag("-fobjc-arc")
        .flag("-std=c++17")
        .compile("nectarlink_mac_sysext");
}

fn build_macos_video_player() {
    println!("cargo::rerun-if-changed=cpp/mac_video_player.mm");
    cc::Build::new()
        .file("cpp/mac_video_player.mm")
        .flag("-fobjc-arc")
        .flag("-std=c++17")
        .compile("nectarlink_mac_video_player");
}

fn build_macos_vcam() {
    println!("cargo::rerun-if-changed=cpp/mac_vcam.mm");
    cc::Build::new()
        .file("cpp/mac_vcam.mm")
        .cpp(true)
        .flag("-fobjc-arc")
        .flag("-std=c++17")
        .compile("nectarlink_mac_vcam");
}

fn build_macos_audio_loopback() {
    println!("cargo::rerun-if-changed=cpp/mac_audio_loopback.mm");
    cc::Build::new()
        .file("cpp/mac_audio_loopback.mm")
        .flag("-fobjc-arc")
        .flag("-std=c++17")
        .compile("nectarlink_mac_audio_loopback");
}

fn build_macos_contacts() {
    println!("cargo::rerun-if-changed=cpp/mac_contacts.mm");
    cc::Build::new()
        .file("cpp/mac_contacts.mm")
        .flag("-fobjc-arc")
        .flag("-std=c++17")
        .compile("nectarlink_mac_contacts");
}
