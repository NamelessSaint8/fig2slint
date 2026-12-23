slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    let app = App::new()?;
    // Application integration points. Bind navigation and domain behavior here.
    app.on_activated(|layer_id| eprintln!("Activated {layer_id}"));
    app.on_edited(|layer_id, _| eprintln!("Edited {layer_id}"));
    // Use app.set_active_screen(Screen::<variant>) for programmatic navigation.
    app.run()
}
