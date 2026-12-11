//! Settings, Connections: certificates trusted on top of the system's.

use super::*;

pub(super) fn rows(v: &mut Vec<(Option<&'static str>, Setting)>, c: &Ctx) {
    let Ctx { cfg, .. } = *c;
    let mut push = |group: &'static str, s: Setting| v.push((Some(group), s));
    push(
        "Connections",
        Setting {
            disabled: None,
            key: Key::CaFile,
            label: "Extra trusted certificate".into(),
            help: "A PEM file with your own certificate authority, for servers whose HTTPS certificate it signed (a homelab CA, step-ca). Trusted on top of what the system trusts, for servers and for streams. Takes effect the next time the app starts.",
            control: Control::Text {
                value: cfg
                    .network
                    .ca_file
                    .as_deref()
                    .map(crate::config::contract_tilde)
                    .unwrap_or_default(),
                empty: "none",
            },
        },
    );
    if crate::extra_certs::phone_supported() {
        push(
            "Connections",
            Setting {
                disabled: None,
                key: Key::TrustPhoneCerts,
                label: "Trust certificates installed on this phone".into(),
                help: "Certificates you added in Android's settings (Security, Encryption & credentials, Install a certificate). Android keeps them from apps unless an app chooses to trust them, since anyone who gets one onto the phone can read its HTTPS. Takes effect the next time the app starts.",
                control: Control::Toggle(cfg.network.trust_phone_certs),
            },
        );
    }
}
