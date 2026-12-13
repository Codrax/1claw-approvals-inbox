// no windows_subsystem attribute: the binary doubles as a CLI

mod api;
mod cli;
mod config;
mod fetch;
// some helpers are only used by the gui
#[cfg_attr(not(feature = "gui"), allow(dead_code))]
mod filter;
#[cfg_attr(not(feature = "gui"), allow(dead_code))]
mod inbox;
#[cfg_attr(not(feature = "gui"), allow(dead_code))]
mod rules;
#[cfg_attr(not(feature = "gui"), allow(dead_code))]
mod timing;
#[cfg(feature = "gui")]
mod app;
#[cfg(feature = "gui")]
mod theme;
#[cfg(feature = "gui")]
mod ui;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(code) = cli::run(&args) {
        std::process::exit(code);
    }
    #[cfg(feature = "gui")]
    {
        let opts = eframe::NativeOptions {
            viewport: eframe::egui::ViewportBuilder::default()
                .with_title("Approvals Inbox")
                .with_app_id("approvals-inbox")
                .with_inner_size([1240.0, 780.0])
                .with_min_inner_size([900.0, 560.0]),
            ..Default::default()
        };
        if let Err(e) = eframe::run_native("Approvals Inbox", opts, Box::new(|cc| Ok(Box::new(app::App::new(cc))))) {
            eprintln!("approvals-inbox: {e}");
            std::process::exit(1);
        }
    }
    #[cfg(not(feature = "gui"))]
    {
        eprintln!("built without the gui, see approvals-inbox --help");
        std::process::exit(2);
    }
}
