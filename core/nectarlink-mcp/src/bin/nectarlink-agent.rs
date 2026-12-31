// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `nectarlink-agent`: what AI agents run to use NectarLink, shipped with the
//! app. `mcp` serves MCP over stdio, `do` runs one action, `actions` lists
//! them, `events` follows what happens. Everything goes through the running app (Settings > AI agents).
//! `widget` is for desktop widgets and panels instead, over the local API.

use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[derive(Parser, Debug)]
#[command(
    name = "nectarlink-agent",
    version,
    about = "Lets AI agents use NectarLink, through the running app"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Serve NectarLink over MCP on stdin and stdout.
    Mcp {
        /// The agent's name, as added in NectarLink.
        #[arg(long, env = "NECTARLINK_AGENT")]
        agent: String,
        /// Only three tools (search, describe, run), for clients with a tool limit.
        #[arg(long)]
        dispatch: bool,
        /// Only these toolsets (comma separated), e.g. core,messages.
        #[arg(long, value_delimiter = ',')]
        toolsets: Vec<String>,
    },
    /// Run one action and print its JSON answer.
    Do {
        /// The action, e.g. devices.list or sms.send.
        action: String,
        #[arg(long, env = "NECTARLINK_AGENT")]
        agent: String,
        /// The arguments as a JSON object.
        #[arg(long)]
        args: Option<String>,
        /// The device, by id or name.
        #[arg(long)]
        device: Option<String>,
        /// Indented output.
        #[arg(long)]
        pretty: bool,
    },
    /// Print events as they happen, one JSON object per line, until stopped.
    Events {
        #[arg(long, env = "NECTARLINK_AGENT")]
        agent: String,
        /// Only these kinds (comma separated), e.g. notification.posted,sms.changed.
        #[arg(long, value_delimiter = ',')]
        kinds: Vec<String>,
        /// Start after this event number instead of now.
        #[arg(long)]
        since: Option<u64>,
        /// Print what's there and stop instead of following.
        #[arg(long)]
        once: bool,
    },
    /// List the actions this agent may use.
    Actions {
        #[arg(long, env = "NECTARLINK_AGENT")]
        agent: String,
        #[arg(long)]
        pretty: bool,
    },
    /// For desktop widgets: print devices, batteries and what's playing as
    /// JSON, or press a button. Needs Settings > Connection > Local automation API.
    Widget {
        /// Print a line now and one for each change, until stopped.
        #[arg(long, conflicts_with_all = ["since", "action"])]
        follow: bool,
        /// Wait until something is different from this `revision` (up to 20 seconds).
        #[arg(long, conflicts_with = "action")]
        since: Option<String>,
        /// The phones' notifications too. Needs Notifications and messages on, under Local automation API.
        #[arg(long, conflicts_with = "action")]
        notifications: bool,
        /// ring, stop_ring, send_clipboard, clear_notifications, dismiss, reply, play, pause, next, previous,
        /// open or send. reply opens it in NectarLink, where it's written.
        action: Option<String>,
        /// For send: the files and folders.
        #[arg(requires = "action")]
        files: Vec<PathBuf>,
        /// The device, by ID or name. For a player, the one it's on (none for this PC's).
        #[arg(long, requires = "action", allow_hyphen_values = true)]
        device: Option<String>,
        /// The player, for play, pause, next and previous.
        #[arg(long, requires = "action", allow_hyphen_values = true)]
        player: Option<String>,
        /// The notification's key, for dismiss and reply.
        // A key can start with a dash: Android's `-1|...` is for all users. So can a name.
        #[arg(long, requires = "action", allow_hyphen_values = true)]
        key: Option<String>,
    },
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    // One thread: it only passes JSON between the agent and the app, and there's
    // one of these for every agent and editor window.
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let code = runtime.block_on(async {
        match &cli.command {
            Command::Mcp { agent, dispatch, toolsets } => {
                nectarlink_mcp::cli::mcp(agent, *dispatch, toolsets).await
            }
            Command::Do { action, agent, args, device, pretty } => {
                nectarlink_mcp::cli::run(agent, action, args.as_deref(), device.as_deref(), *pretty).await
            }
            Command::Actions { agent, pretty } => nectarlink_mcp::cli::list(agent, *pretty).await,
            Command::Events { agent, kinds, since, once } => {
                nectarlink_mcp::cli::events(agent, kinds, *since, *once).await
            }
            Command::Widget { follow: true, notifications, .. } => {
                nectarlink_mcp::widget::follow(*notifications).await
            }
            Command::Widget { action: Some(action), files, device, .. } if action == "send" => {
                nectarlink_mcp::widget::send_files(device.as_deref(), files).await
            }
            Command::Widget { action: Some(action), files, .. } if !files.is_empty() => {
                anyhow::bail!("only send takes files, not {action}")
            }
            Command::Widget { action: Some(action), device, player, key, .. } => {
                nectarlink_mcp::widget::press(nectarlink_mcp::widget::Press {
                    action,
                    device: device.as_deref(),
                    player: player.as_deref(),
                    key: key.as_deref(),
                })
                .await
            }
            Command::Widget { since, notifications, .. } => {
                nectarlink_mcp::widget::show(since.as_deref(), *notifications).await
            }
        }
    })?;
    std::process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notification_for_all_users_can_be_dismissed() {
        let key = "-1|com.android.systemui|3|low_battery|10088";
        let words = ["nectarlink-agent", "widget", "dismiss", "--device", "-Pixel", "--key", key];
        let Command::Widget { action, device, key: named, player, files, .. } =
            Cli::try_parse_from(words).expect("a key like any other").command
        else {
            panic!("a widget's button");
        };
        assert_eq!((action.as_deref(), device.as_deref()), (Some("dismiss"), Some("-Pixel")));
        assert_eq!((named.as_deref(), player, files), (Some(key), None, Vec::new()));
    }
}
