// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `apk-wifi-list` — one survey, printed as the leaves the agent would say,
//! and done. No broker. `--scan` asks for a fresh scan first (needs
//! CAP_NET_ADMIN) and waits for it. A second binary because `apk-wifi`'s
//! `main` is the runner's.

fn main() {
    let settings = match apkaudio_wifi::Settings::load() {
        Ok(s) => s,
        Err(why) => {
            eprintln!("🛑 {why}");
            std::process::exit(2);
        }
    };
    let scan = std::env::args().any(|a| a == "--scan");
    let max_age = settings.bss_max_age.as_millis() as u32;
    let mut nl = None;
    let mut asked = None;
    if scan {
        asked = apkaudio_wifi::survey::survey(&settings.sysfs_root, &mut nl, true, max_age).scan;
        std::thread::sleep(std::time::Duration::from_secs(6));
    }
    let mut snap = apkaudio_wifi::survey::survey(&settings.sysfs_root, &mut nl, false, max_age);
    snap.scan = asked.or(Some(apkaudio_wifi::survey::ScanMode::Cached("not asked (pass --scan)".into())));
    let host = apkaudio_wifi::host_name();
    for r in &snap.radios {
        for (t, v) in apkaudio_wifi::publish::radio_fields(r, &snap.scan.as_ref().map(|m| m.word()).unwrap_or_default(), &host, 0) {
            println!("{t} = {v}");
        }
    }
    for n in &snap.networks {
        for (t, v) in apkaudio_wifi::publish::network_fields(n, 0) {
            println!("{t} = {v}");
        }
    }
    let nm = match apkaudio_wifi::nm::Manager::connect() {
        Ok(m) => format!("present {}", m.version),
        Err(why) => format!("absent ({why})"),
    };
    eprintln!("{}", apkaudio_wifi::publish::detail(&snap, &nm));
}
