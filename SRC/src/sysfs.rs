// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! sysfs — the radios as the kernel's device model lists them.
//!
//! Owns: `/sys/class/ieee80211/phy*` (the radio, its permanent MAC, its
//! driver and bus identity), the `phy80211` link from each net interface to
//! its radio, the interface's operstate, and `/sys/class/rfkill` (soft and
//! hard blocks). Must not: speak netlink.
//!
//! WHY sysfs AS WELL AS nl80211. A radio that is rfkill-blocked, or whose
//! interface is down, is still a radio — sysfs lists it when nl80211 has
//! little to say about it. And the radio's identity (its permanent MAC,
//! `phyN/macaddress`) lives here: an interface's MAC can be randomized.
//! `/sys` is the host's in any container, so no mount is needed.

use std::path::{Path, PathBuf};

/// One radio as sysfs sees it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Radio {
    /// `phy0`.
    pub phy: String,
    /// `phy0/index`.
    pub index: Option<u32>,
    /// The permanent MAC, lowercased — the radio's identity.
    pub mac: String,
    pub driver: String,
    /// `pci`, `usb`, `sdio`, `platform` — the bus the radio hangs off.
    pub bus: String,
    /// `8086:2723` (PCI vendor:device or USB idVendor:idProduct), when known.
    pub hardware_id: String,
    /// The USB product string or the PCI modalias — what a human reads.
    pub product: String,
    pub interfaces: Vec<NetIface>,
    pub rfkill: Vec<Rfkill>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetIface {
    pub name: String,
    pub mac: String,
    pub operstate: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rfkill {
    /// `rfkill1`.
    pub id: String,
    /// What the switch is called — `phy0`, `ideapad_wlan`.
    pub name: String,
    pub soft: bool,
    pub hard: bool,
}

fn read(p: &Path) -> String {
    std::fs::read_to_string(p).map(|s| s.trim().to_string()).unwrap_or_default()
}

fn link_name(p: &Path) -> String {
    std::fs::read_link(p)
        .ok()
        .and_then(|t| t.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_default()
}

fn dir_names(p: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(p)
        .map(|it| it.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    v.sort();
    v
}

/// Every wlan rfkill switch: the ones named after a radio, and the platform
/// ones (a laptop's Wi-Fi key) that block every radio at once.
pub fn rfkills(sys: &Path) -> Vec<Rfkill> {
    let root = sys.join("class/rfkill");
    dir_names(&root)
        .into_iter()
        .filter_map(|id| {
            let d = root.join(&id);
            (read(&d.join("type")) == "wlan").then(|| Rfkill {
                name: read(&d.join("name")),
                soft: read(&d.join("soft")) == "1",
                hard: read(&d.join("hard")) == "1",
                id,
            })
        })
        .collect()
}

/// Every radio, with its interfaces and the rfkill switches that bear on it.
pub fn radios(sys: &Path) -> Vec<Radio> {
    let class = sys.join("class/ieee80211");
    let net = sys.join("class/net");
    let switches = rfkills(sys);
    let ifaces: Vec<(String, String)> =
        dir_names(&net).into_iter().map(|n| (link_name(&net.join(&n).join("phy80211")), n)).filter(|(phy, _)| !phy.is_empty()).collect();
    dir_names(&class)
        .into_iter()
        .map(|phy| {
            let d = class.join(&phy);
            let dev = d.join("device");
            let bus = link_name(&dev.join("subsystem"));
            let (hardware_id, product) = identity(&dev, &bus);
            let interfaces = ifaces
                .iter()
                .filter(|(p, _)| *p == phy)
                .map(|(_, n)| NetIface {
                    name: n.clone(),
                    mac: read(&net.join(n).join("address")).to_lowercase(),
                    operstate: read(&net.join(n).join("operstate")),
                })
                .collect();
            // A switch named after this phy is its own; a switch named after
            // no phy at all is a platform key that blocks every radio.
            let rfkill = switches.iter().filter(|s| s.name == phy || !s.name.starts_with("phy")).cloned().collect();
            Radio {
                index: read(&d.join("index")).parse().ok(),
                mac: read(&d.join("macaddress")).to_lowercase(),
                driver: link_name(&dev.join("driver")),
                bus,
                hardware_id,
                product,
                interfaces,
                rfkill,
                phy,
            }
        })
        .collect()
}

/// `(vendor:device, product)` for a PCI or USB radio. A USB radio's `device`
/// is the interface; the ids are one directory up.
fn identity(dev: &Path, bus: &str) -> (String, String) {
    let hex = |p: PathBuf| read(&p).trim_start_matches("0x").to_lowercase();
    match bus {
        "pci" => {
            let id = format!("{}:{}", hex(dev.join("vendor")), hex(dev.join("device")));
            let sub = format!("{}:{}", hex(dev.join("subsystem_vendor")), hex(dev.join("subsystem_device")));
            (id, format!("PCI {sub}"))
        }
        "usb" => {
            let up = dev.join("..");
            let id = format!("{}:{}", read(&up.join("idVendor")), read(&up.join("idProduct")));
            let product = [read(&up.join("manufacturer")), read(&up.join("product"))].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" ");
            (id, product)
        }
        _ => (String::new(), read(&dev.join("modalias"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn tree() -> PathBuf {
        let root = std::env::temp_dir().join(format!("apk-wifi-sysfs-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&root);
        let w = |p: &str, s: &str| {
            let p = root.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, s).unwrap();
        };
        // the PCI device and its driver
        w("devices/pci0000:00/0000:00:14.3/vendor", "0x8086\n");
        w("devices/pci0000:00/0000:00:14.3/device", "0x2723\n");
        w("devices/pci0000:00/0000:00:14.3/subsystem_vendor", "0x8086\n");
        w("devices/pci0000:00/0000:00:14.3/subsystem_device", "0x0084\n");
        w("bus/pci/drivers/iwlwifi/.keep", "");
        w("bus/pci/.keep", "");
        let dev = root.join("devices/pci0000:00/0000:00:14.3");
        symlink(root.join("bus/pci/drivers/iwlwifi"), dev.join("driver")).unwrap();
        symlink(root.join("bus/pci"), dev.join("subsystem")).unwrap();
        // the phy
        w("class/ieee80211/phy0/index", "0\n");
        w("class/ieee80211/phy0/macaddress", "AA:BB:CC:00:11:22\n");
        symlink(&dev, root.join("class/ieee80211/phy0/device")).unwrap();
        // its interface, and a wired one that is not a radio
        w("class/net/wlp0s20f3/address", "de:ad:be:ef:00:01\n");
        w("class/net/wlp0s20f3/operstate", "up\n");
        symlink(root.join("class/ieee80211/phy0"), root.join("class/net/wlp0s20f3/phy80211")).unwrap();
        w("class/net/eno1/address", "11:22:33:44:55:66\n");
        // rfkill: the phy's own, a platform key, and a bluetooth one
        for (id, ty, name, soft) in [("rfkill1", "wlan", "phy0", "0"), ("rfkill0", "wlan", "ideapad_wlan", "1"), ("rfkill2", "bluetooth", "hci0", "0")] {
            w(&format!("class/rfkill/{id}/type"), ty);
            w(&format!("class/rfkill/{id}/name"), name);
            w(&format!("class/rfkill/{id}/soft"), soft);
            w(&format!("class/rfkill/{id}/hard"), "0");
        }
        root
    }

    #[test]
    fn a_pci_radio_reads_whole() {
        let root = tree();
        let r = radios(&root);
        assert_eq!(r.len(), 1);
        let r = &r[0];
        assert_eq!(r.phy, "phy0");
        assert_eq!(r.mac, "aa:bb:cc:00:11:22");
        assert_eq!(r.driver, "iwlwifi");
        assert_eq!(r.bus, "pci");
        assert_eq!(r.hardware_id, "8086:2723");
        assert_eq!(r.interfaces, vec![NetIface { name: "wlp0s20f3".into(), mac: "de:ad:be:ef:00:01".into(), operstate: "up".into() }]);
        let names: Vec<_> = r.rfkill.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["ideapad_wlan", "phy0"]);
        assert!(r.rfkill.iter().any(|s| s.soft));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn no_sysfs_is_no_radios_not_an_error() {
        assert!(radios(Path::new("/nonexistent/sys")).is_empty());
    }
}
