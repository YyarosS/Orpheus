slint::include_modules!();

fn main() -> anyhow::Result<()> {
    let ui = MainWindow::new()?;
    ui.run()?;
    Ok(())
}
