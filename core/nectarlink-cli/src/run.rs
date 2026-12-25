// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;
use crate::commands::{comms, devices, diagnostics, files, mirror_media, phone, storage};

/// Runs `cli`'s command on the started `node`.
pub(crate) async fn run(cli: &Cli, node: &Node) -> Result<()> {
    match &cli.command {
        Command::Id => devices::id(node).await,
        Command::Pair => pair(node).await,
        Command::Join { link } => devices::join(node, link).await,
        Command::Nearby { device: None, wait } => devices::look_nearby(node, *wait).await,
        Command::Nearby { device: Some(device), .. } => nearby(node, parse_id(device)?).await,
        Command::Devices { wait } => devices::list(node, *wait).await,
        Command::Ring { device, off } => devices::ring(node, device, *off).await,
        Command::Send { device, files, open } => files::send(cli, node, device, files, *open).await,
        Command::Record { device, duration, file, markers } => {
            files::record(cli, node, device, *duration, file, markers).await
        }
        Command::Clip { device, text, image } => comms::clip(node, device, text, image).await,
        Command::Dismiss { device, key } => comms::dismiss(node, device, key).await,
        Command::Act { device, key, action, reply } => comms::act(node, device, key, action, reply).await,
        Command::Connect { device, addrs } => devices::connect(node, device, addrs).await,
        Command::Unpair { device } => devices::unpair(node, device).await,
        Command::LinkTest { device, over_relay } => diagnostics::link_test(node, device, *over_relay).await,
        Command::Caps { device, wait } => diagnostics::caps(node, device, *wait).await,
        Command::Toggle { device, name: None, .. } => devices::list_toggles(node, device).await,
        Command::Toggle { device, name: Some(name), state } => {
            devices::set_toggle(node, device, name, state).await
        }
        Command::Toggles { device, action: None } => phone::quick_settings(node, device).await,
        Command::Toggles { device, action: Some(TogglesArg::Set { id: toggle_id, value }) } => {
            phone::set_quick_setting(node, device, toggle_id, value).await
        }
        Command::Run => watch(node, false).await,
        Command::Photos { device: None, .. } => files::watch_photos(cli, node).await,
        Command::Photos { device: Some(device), action } => files::photos(cli, node, device, action).await,
        Command::Input { device, session, action } => {
            mirror_media::input(cli, node, device, *session, action).await
        }
        Command::Remote { device, action } => mirror_media::remote(cli, node, device, action).await,
        Command::Deck { device, action: None } => phone::deck(node, device).await,
        Command::Deck { device, action: Some(DeckArg::Press { tile }) } => {
            phone::deck_press(node, device, tile).await
        }
        Command::Deck { device, action: Some(DeckArg::Volume { level }) } => {
            phone::deck_volume(node, device, *level).await
        }
        Command::Deck { device, action: Some(DeckArg::Mute { state }) } => {
            phone::deck_mute(node, device, state).await
        }
        Command::Storage { device, at, action } => storage::storage(node, device, at, action).await,
        Command::Apps { device, at } => mirror_media::apps(node, device, at).await,
        Command::Mirror { device, out, seconds, at, sound, app, tap, resize } => {
            mirror_media::mirror(
                cli,
                node,
                mirror_media::MirrorArgs { device, out, seconds: *seconds, at, sound, app, tap, resize },
            )
            .await
        }
        Command::Mic { device, seconds, wav, wait } => {
            mirror_media::mic(cli, node, device, *seconds, wav, *wait).await
        }
        Command::Watch { device, out, seconds, sound, wait } => {
            mirror_media::watch_playback(cli, node, device, out, *seconds, sound, *wait).await
        }
        Command::Screen { video, width, height, fps, sound, apps } => {
            mirror_media::screen(
                cli,
                node,
                mirror_media::ScreenArgs {
                    video,
                    width: *width,
                    height: *height,
                    fps: *fps,
                    sound,
                    apps: *apps,
                },
            )
            .await
        }
        Command::Webcam { video, width, height, fps, camera, to } => {
            mirror_media::webcam(
                cli,
                node,
                mirror_media::WebcamArgs { video, width: *width, height: *height, fps: *fps, camera, to },
            )
            .await
        }
        Command::Texts => comms::texts(cli, node).await,
        Command::IncomingCall { number, caller, basic, answered, app } => {
            comms::incoming_call(cli, node, number, caller, *basic, *answered, app).await
        }
        Command::Demo { call, art, photos, messages } => {
            phone::demo(cli, node, *call, art, *photos, *messages).await
        }
        Command::Sms { device, action } => comms::sms(cli, node, device, action).await,
        Command::Call { device, number, limit } => comms::call(cli, node, device, number, *limit).await,
        Command::Contacts { device, query, offset, limit } => {
            comms::contacts(cli, node, device, query, *offset, *limit).await
        }
        Command::Calls { auto, script } => comms::calls(cli, node, auto, script).await,
        Command::Power { device, action } => devices::power(node, device, action).await,
        Command::Wake { device } => devices::wake(node, device).await,
        Command::Open { device, url, at_seconds } => devices::open(node, device, url, at_seconds).await,
        Command::Media { device, action, player, position } => {
            mirror_media::media(node, device, action, player, position).await
        }
        Command::Play { title, artist, app, length, art } => {
            mirror_media::play_media(cli, node, title, artist, app, *length, art).await
        }
        Command::Photo { path, preview } => files::serve_photo(cli, node, path, preview).await,
        Command::Notify {
            title,
            text,
            app,
            key,
            reply,
            silent,
            ongoing,
            image,
            also,
            progress,
            indeterminate,
            chip,
            segments,
            points,
            chronometer,
            countdown,
            updates,
            remove,
        } => {
            comms::notify(
                cli,
                node,
                comms::NotifyArgs {
                    title,
                    text,
                    app,
                    key,
                    reply: *reply,
                    silent: *silent,
                    ongoing: *ongoing,
                    image,
                    also,
                    progress,
                    indeterminate: *indeterminate,
                    chip,
                    segments,
                    points,
                    chronometer: *chronometer,
                    countdown,
                    updates,
                    remove: *remove,
                },
            )
            .await
        }
        Command::NotifyWhen { .. }
        | Command::Mcp { .. }
        | Command::Do { .. }
        | Command::Events { .. }
        | Command::Actions { .. }
        | Command::Daemon { .. }
        | Command::Status
        | Command::Stop => unreachable!("handled in main"),
    }
}
