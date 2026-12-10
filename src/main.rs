#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

mod battery;
mod gui;

use battery::{query_mouse_battery, wait_for_battery_event};
use std::time::Duration;

#[cfg(target_os = "windows")]
fn attach_parent_console() {
    #[link(name = "kernel32")]
    extern "system" {
        fn AttachConsole(dwProcessId: u32) -> i32;
    }
    unsafe {
        let _ = AttachConsole(u32::MAX); // ATTACH_PARENT_PROCESS
    }
}

fn print_cli(json_mode: bool) {
    // Prefer the mouse's own battery report; fall back to the (10%-step) query.
    let info = wait_for_battery_event(Duration::from_secs(3)).unwrap_or_else(query_mouse_battery);
    if json_mode {
        println!(
            "{}",
            serde_json::to_string_pretty(&info).unwrap_or_else(|_| "{}".to_string())
        );
        return;
    }

    println!("================================================");
    println!("   ATTACK SHARK MOUSE BATTERY STATUS");
    println!("================================================");

    if !info.connected {
        println!("Status:       [DISCONNECTED]");
        println!("Details:      {}", info.detail);
        println!("================================================");
        std::process::exit(1);
    }

    let conn = info
        .connection_type
        .as_deref()
        .unwrap_or("2.4G Wireless");
    let power = if info.charging {
        "Charging (Dock/Cable)"
    } else {
        "Operating on Battery"
    };

    println!("Device:       {}", info.model);
    println!("Connection:   {}", conn);
    match info.percentage {
        None => {
            println!("Battery:      N/A (Waiting for HID)");
            println!("Power State:  {}", power);
            println!("Hint:         {}", info.detail);
        }
        Some(pct) => {
            let filled = ((pct as f32 / 100.0) * 20.0).round() as usize;
            let bar = format!("[{}{}]", "#".repeat(filled), "-".repeat(20 - filled));
            println!("Battery:      {}% {}", pct, bar);
            let src = if info.source == "event" {
                "Mouse battery report"
            } else {
                "Query (estimate, 10% steps)"
            };
            println!("Source:       {}", src);
            println!("Power State:  {}", power);
        }
    }
    println!("================================================");
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let cli = args.iter().any(|a| a == "--cli" || a == "-c");
    let json = args.iter().any(|a| a == "--json" || a == "-j");

    if cli || json {
        #[cfg(target_os = "windows")]
        attach_parent_console();
        print_cli(json);
    } else {
        gui::run_gui();
    }
}
