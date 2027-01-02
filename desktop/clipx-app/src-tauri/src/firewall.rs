//! Firewall guidance. Clipx never changes the firewall from here: Windows is
//! configured by the installer, and on Linux and macOS the user decides.

use std::process::Command;

use serde::Serialize;

/// Discovery port and preferred transport port (see clipx-core).
const DISCOVERY_PORT: u16 = 9999;
const TRANSPORT_PORT: u16 = 8080;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FirewallGuidance {
    platform: &'static str,
    /// The detected firewall manager, if any.
    manager: Option<String>,
    /// Windows only: whether the installer's rules are present.
    configured: Option<bool>,
    add_commands: Vec<String>,
    remove_commands: Vec<String>,
    note: String,
}

fn output(program: &str, args: &[&str]) -> Option<(bool, String)> {
    let mut command = Command::new(program);
    command.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = command
        .output()
        .inspect_err(|error| tracing::debug!(%program, %error, "firewall check could not run"))
        .ok()?;
    Some((
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    ))
}

#[tauri::command]
pub async fn get_firewall_guidance() -> FirewallGuidance {
    if cfg!(windows) {
        windows()
    } else if cfg!(target_os = "macos") {
        macos()
    } else {
        linux()
    }
}

fn windows() -> FirewallGuidance {
    let present = |protocol: &str| {
        let name = format!("name=Clipx local network ({protocol}-In)");
        output("netsh", &["advfirewall", "firewall", "show", "rule", &name]).map(|(ok, _)| ok)
    };
    FirewallGuidance {
        platform: "windows",
        manager: Some("Windows Defender Firewall".into()),
        configured: present("TCP").zip(present("UDP")).map(|(t, u)| t && u),
        add_commands: Vec::new(),
        remove_commands: Vec::new(),
        note: "The Clipx installer allows devices on your local network to reach Clipx. \
               If the rule is missing, run the installer again and accept the request. \
               A rule that blocks Clipx, or another security product, still takes priority."
            .into(),
    }
}

fn macos() -> FirewallGuidance {
    const TOOL: &str = "sudo /usr/libexec/ApplicationFirewall/socketfilterfw";
    let core = std::env::current_exe()
        .ok()
        .and_then(|p| Some(p.parent()?.join("clipx-core")))
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "/Applications/Clipx.app/Contents/MacOS/clipx-core".into());
    let quoted = shell_quote(&core);
    FirewallGuidance {
        platform: "macos",
        manager: Some("macOS Application Firewall".into()),
        configured: None,
        add_commands: vec![
            format!("{TOOL} --add {quoted}"),
            format!("{TOOL} --unblockapp {quoted}"),
        ],
        remove_commands: vec![format!("{TOOL} --remove {quoted}")],
        note:
            "Only needed if the macOS firewall is on; you can also choose Allow when macOS asks. \
               The rule covers the Clipx app on any port, but macOS cannot limit it to your local \
               subnet. An update may ask again. Also allow Clipx under Privacy & Security → Local \
               Network if macOS lists it there."
                .into(),
    }
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn service_active(name: &str) -> bool {
    output("systemctl", &["is-active", "--quiet", name]).is_some_and(|(ok, _)| ok)
}

/// IPv4 subnets of the interfaces that can plausibly reach local peers.
fn local_subnets() -> Vec<String> {
    let Some((true, text)) = output("ip", &["-o", "-4", "addr", "show", "scope", "global"]) else {
        return Vec::new();
    };
    let mut subnets = Vec::new();
    for line in text.lines() {
        let mut words = line.split_whitespace();
        let Some(interface) = words.nth(1) else {
            continue;
        };
        if [
            "docker",
            "br-",
            "veth",
            "virbr",
            "tun",
            "tap",
            "wg",
            "tailscale",
        ]
        .iter()
        .any(|p| interface.starts_with(p))
        {
            continue;
        }
        let Some((address, prefix)) = words.nth(1).and_then(|cidr| cidr.split_once('/')) else {
            continue;
        };
        let (Ok(address), Ok(prefix)) =
            (address.parse::<std::net::Ipv4Addr>(), prefix.parse::<u32>())
        else {
            continue;
        };
        if !(1..=30).contains(&prefix) {
            continue;
        }
        let network = u32::from(address) & (u32::MAX << (32 - prefix));
        let subnet = format!("{}/{prefix}", std::net::Ipv4Addr::from(network));
        if !subnets.contains(&subnet) {
            subnets.push(subnet);
        }
    }
    subnets
}

/// The range the system picks from when the preferred transport port is taken.
fn dynamic_ports() -> (u16, u16) {
    std::fs::read_to_string("/proc/sys/net/ipv4/ip_local_port_range")
        .ok()
        .and_then(|text| {
            let mut parts = text.split_whitespace().map(|p| p.parse::<u16>());
            Some((parts.next()?.ok()?, parts.next()?.ok()?))
        })
        .unwrap_or((32768, 60999))
}

fn linux() -> FirewallGuidance {
    let ufw = std::fs::read_to_string("/etc/ufw/ufw.conf").is_ok_and(|c| {
        c.lines()
            .any(|l| l.trim().eq_ignore_ascii_case("ENABLED=yes"))
    });
    let manager = if ufw {
        Some("UFW")
    } else if service_active("firewalld") {
        Some("firewalld")
    } else if service_active("nftables") {
        Some("nftables")
    } else {
        None
    };

    let (low, high) = dynamic_ports();
    let subnets = local_subnets();
    let mut add = Vec::new();
    let mut remove = Vec::new();
    for subnet in &subnets {
        let ports = [
            ("udp", DISCOVERY_PORT.to_string()),
            ("tcp", TRANSPORT_PORT.to_string()),
            ("tcp", format!("{low}:{high}")),
        ];
        for (protocol, port) in ports {
            match manager {
                Some("UFW") => {
                    let rule = format!("allow from {subnet} to any port {port} proto {protocol}");
                    add.push(format!("sudo ufw {rule}"));
                    remove.push(format!("sudo ufw delete {rule}"));
                }
                Some("firewalld") => {
                    let port = port.replace(':', "-");
                    let rule = format!(
                        "'rule family=\"ipv4\" source address=\"{subnet}\" port port=\"{port}\" protocol=\"{protocol}\" accept'"
                    );
                    add.push(format!(
                        "sudo firewall-cmd --permanent --add-rich-rule={rule}"
                    ));
                    remove.push(format!(
                        "sudo firewall-cmd --permanent --remove-rich-rule={rule}"
                    ));
                }
                Some("nftables") => {
                    let port = port.replace(':', "-");
                    add.push(format!(
                        "sudo nft insert rule inet filter input ip saddr {subnet} {protocol} dport {port} accept comment '\"clipx\"'"
                    ));
                }
                _ => {}
            }
        }
    }
    if manager == Some("firewalld") && !add.is_empty() {
        add.push("sudo firewall-cmd --reload".into());
        remove.push("sudo firewall-cmd --reload".into());
    }
    if manager == Some("nftables") && !add.is_empty() {
        remove.push("sudo nft -a list chain inet filter input".into());
        remove.push(
            "sudo nft delete rule inet filter input handle <number of each clipx rule>".into(),
        );
    }

    let scope = format!(
        "Clipx needs UDP {DISCOVERY_PORT} and TCP {TRANSPORT_PORT}. If {TRANSPORT_PORT} is taken it \
         uses another port, so the range {low}-{high} is included."
    );
    let note = match manager {
        None => format!(
            "No UFW, firewalld or nftables service was detected, which does not prove there is no \
             firewall. In whatever you use, allow incoming traffic from your local subnet only. {scope}"
        ),
        _ if subnets.is_empty() => {
            format!("Connect to your local network to get commands for its subnet. {scope}")
        }
        Some("nftables") => format!(
            "These assume an “inet filter input” chain; check with “sudo nft list ruleset” first. \
             They last until the rules are reloaded. {scope}"
        ),
        _ => format!("The rules only admit devices on your current local subnet. {scope}"),
    };

    FirewallGuidance {
        platform: "linux",
        manager: manager.map(str::to_string),
        configured: None,
        add_commands: add,
        remove_commands: remove,
        note,
    }
}
