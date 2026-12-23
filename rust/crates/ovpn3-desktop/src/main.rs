#[cfg(feature = "desktop")]
mod commands;
mod probes;
#[cfg(feature = "desktop")]
mod shell;
#[cfg(feature = "desktop")]
mod tray;
fn main() {
    let options = match ovpn3_desktop::Options::parse(std::env::args().skip(1)) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2)
        }
    };
    let token = std::env::var("XDG_ACTIVATION_TOKEN")
        .ok()
        .or_else(|| std::env::var("DESKTOP_STARTUP_ID").ok());
    let _instance = if options.skips_instance_lock() {
        None
    } else {
        Some(
            match ovpn3_desktop::instance::Instance::acquire(
                options.data_root.as_deref(),
                token.as_deref(),
                None,
            ) {
                Ok(ovpn3_desktop::instance::AcquireOutcome::Primary(instance)) => instance,
                Ok(ovpn3_desktop::instance::AcquireOutcome::Activated) => return,
                Ok(ovpn3_desktop::instance::AcquireOutcome::LegacyRunning) => {
                    if let Ok(rt) = tokio::runtime::Runtime::new() {
                        rt.block_on(
                            ovpn3_desktop::startup_notice::StartupNotice::LegacyRunning
                                .show(options.data_root.as_deref()),
                        );
                    }
                    return;
                }
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            },
        )
    };
    if options.legacy_name {
        eprintln!("Cảnh báo: bỏ qua -name legacy");
    }
    if options.probe || options.spike_check {
        let result = tokio::runtime::Runtime::new().unwrap().block_on(async {
            probes::probe().await?;
            if options.spike_check {
                println!("T-M0-PORTAL response={}", probes::portal().await?);
            }
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
        });
        if let Err(e) = result {
            eprintln!("Probe: {e}");
            std::process::exit(1)
        }
        return;
    }
    #[cfg(feature = "desktop")]
    shell::run(options, _instance);
    #[cfg(not(feature = "desktop"))]
    eprintln!("Bật feature desktop để mở giao diện");
}
