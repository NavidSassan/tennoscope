//! The one pinned revision of warframe-public-export-plus (MIT, calamity-inc) that every fork
//! feature reads. F14 fetches its exports at runtime from jsDelivr; a feature that generates data
//! from it records the same version. npm versions are immutable, so the pin is exact.

pub const PEPLUS_VERSION: &str = "0.6.13";
pub const PEPLUS_HOST: &str = "cdn.jsdelivr.net";

/// `file` is an export's file name, such as `ExportSyndicates.json`.
pub fn peplus_url(file: &str) -> String {
    format!("https://{PEPLUS_HOST}/npm/warframe-public-export-plus@{PEPLUS_VERSION}/{file}")
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_url_pins_an_exact_version() {
        assert_eq!(
            super::peplus_url("ExportVendors.json"),
            "https://cdn.jsdelivr.net/npm/warframe-public-export-plus@0.6.13/ExportVendors.json"
        );
    }
}
