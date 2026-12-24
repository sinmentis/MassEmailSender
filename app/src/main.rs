#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;

use mes_core::{Db, Engine, Error, engine::Options, secrets::Secrets};
use std::{path::PathBuf, sync::Arc};
use tauri::{Emitter, Manager, WindowEvent};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

pub struct State {
    pub db: Arc<Db>,
    pub secrets: Arc<Secrets>,
    pub engine: Arc<Engine>,
}

fn main() {
    let result = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let state = match open(app.handle()) {
                Ok(state) => state,
                Err(e) => {
                    app.dialog()
                        .message(startup_message(&e))
                        .kind(MessageDialogKind::Error)
                        .title("MassEmailSender")
                        .blocking_show();
                    std::process::exit(1);
                }
            };
            app.manage(state);
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event
                && window.state::<State>().engine.is_running()
            {
                api.prevent_close();
                confirm_close(window.clone());
            }
        })
        .invoke_handler(commands::handler())
        .run(tauri::generate_context!());
    if let Err(e) = result {
        eprintln!("MassEmailSender could not start: {e}");
        std::process::exit(1);
    }
}

fn open(app: &tauri::AppHandle) -> Result<State, Error> {
    // Lets tests, and people who carry the program on a stick, keep the data elsewhere.
    let dir = match std::env::var_os("MES_DATA_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => app.path().app_data_dir().map_err(|e| Error::new("file", e))?,
    };
    let db = Arc::new(Db::open(&dir)?);
    let secrets = Arc::new(Secrets::system());
    let handle = app.clone();
    let notify = Arc::new(move |id: i64| {
        let _ = handle.emit("campaign-changed", id);
    });
    let engine = Engine::new(db.clone(), secrets.clone(), Options::default(), notify);
    Ok(State { db, secrets, engine })
}

fn startup_message(e: &Error) -> String {
    match e.code {
        "already_running" => "MassEmailSender is already running.\nMassEmailSender 已经在运行。".into(),
        "database_too_new" => {
            "The data was written by a newer version. Please update MassEmailSender.\n数据由更新的版本创建，请升级 MassEmailSender。".into()
        }
        _ => format!("The data could not be opened.\n无法打开数据。\n\n{e}"),
    }
}

/// Closing in the middle of a campaign is safe, but should not happen by accident.
fn confirm_close(window: tauri::Window) {
    let dialog = window
        .dialog()
        .message("Messages are still being sent. If you close now, you can resume later.\n\n邮件仍在发送。现在关闭的话，之后可以继续发送。")
        .title("MassEmailSender")
        .buttons(MessageDialogButtons::OkCancelCustom("Close 关闭".into(), "Keep sending 继续发送".into()));
    dialog.show(move |close| {
        if !close {
            return;
        }
        tauri::async_runtime::spawn(async move {
            let state = window.state::<State>();
            state.engine.pause_all();
            // Give the message on its way a moment to be confirmed.
            for _ in 0..100 {
                if !state.engine.is_running() {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
            let _ = window.destroy();
        });
    });
}
